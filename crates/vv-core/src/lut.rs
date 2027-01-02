//! Parser and CPU reference evaluator for .cube files.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;
use thiserror::Error;

use std::{collections::HashMap, path::Path};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum LutSource {
    Embedded(#[serde(serialize_with = "write_cube", deserialize_with = "read_cube")] Arc<Cube>),
    Linked {
        relative: String,
        sha256: String,
        #[serde(skip)]
        loaded: Option<Arc<Cube>>,
    },
    /// A second use of an embedded table in the same project file.
    Duplicate(String),
}

impl From<Cube> for LutSource {
    fn from(cube: Cube) -> Self {
        Self::Embedded(Arc::new(cube))
    }
}

impl LutSource {
    pub fn data(&self) -> Option<&Arc<Cube>> {
        match self {
            Self::Embedded(cube) => Some(cube),
            Self::Linked { loaded, .. } => loaded.as_ref(),
            Self::Duplicate(_) => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LutFile {
    pub name: String,
    pub cube: LutSource,
}

impl PartialEq for LutFile {
    fn eq(&self, other: &Self) -> bool {
        if self.name != other.name {
            return false;
        }
        match (&self.cube, &other.cube) {
            (LutSource::Embedded(a), LutSource::Embedded(b)) => Arc::ptr_eq(a, b),
            (
                LutSource::Linked {
                    relative: a,
                    sha256: x,
                    loaded: l,
                },
                LutSource::Linked {
                    relative: b,
                    sha256: y,
                    loaded: r,
                },
            ) => a == b && x == y && l.is_some() == r.is_some(),
            (LutSource::Duplicate(a), LutSource::Duplicate(b)) => a == b,
            _ => false,
        }
    }
}

fn fingerprint(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn read_local(root: &Path, relative: &str, expected: Option<&str>) -> Result<Arc<Cube>, String> {
    use std::io::Read;
    if relative.is_empty()
        || relative.contains(['\\', ':'])
        || relative.split('/').any(|s| matches!(s, "" | "." | ".."))
        || !relative.to_ascii_lowercase().ends_with(".cube")
    {
        return Err("invalid LUT path".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let path = root
        .join(relative)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err("LUT outside the selected folder".into());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(128 * 1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if expected.is_some_and(|hash| hash != fingerprint(text.as_bytes())) {
        return Err("LUT contents changed".into());
    }
    Cube::parse(&text).map(Arc::new).map_err(|e| e.to_string())
}

impl LutFile {
    pub fn link(root: &Path, path: &Path) -> Result<Self, String> {
        let local = path.strip_prefix(root).map_err(|e| e.to_string())?;
        let relative = local
            .to_str()
            .ok_or("invalid LUT filename")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        let cube = read_local(root, &relative, None)?;
        Ok(Self {
            name: relative.rsplit('/').next().unwrap_or_default().into(),
            cube: LutSource::Linked {
                relative,
                sha256: cube.sha256.clone(),
                loaded: Some(cube),
            },
        })
    }

    pub fn embedded(&self) -> Option<Self> {
        Some(Self {
            name: self.name.clone(),
            cube: LutSource::Embedded(self.cube.data()?.clone()),
        })
    }
}

impl crate::Project {
    fn lut_files_mut(&mut self) -> impl Iterator<Item = &mut LutFile> {
        self.timelines
            .values_mut()
            .flat_map(|t| &mut t.tracks)
            .flat_map(|t| &mut t.clips)
            .flat_map(|c| &mut c.effects.filters)
            .filter_map(|f| f.lut.as_mut())
    }

    fn copies(&self) -> impl Iterator<Item = &Arc<Cube>> {
        self.timelines
            .values()
            .flat_map(|t| &t.tracks)
            .flat_map(|t| &t.clips)
            .flat_map(|c| &c.effects.filters)
            .filter_map(|f| match &f.lut.as_ref()?.cube {
                LutSource::Embedded(c) => Some(c),
                _ => None,
            })
    }

    pub(crate) fn deduplicate_luts(&self) -> Option<Self> {
        let mut seen = std::collections::HashSet::new();
        if self.copies().all(|c| seen.insert(&c.sha256)) {
            return None;
        }
        let mut copy = self.clone();
        let mut saved = std::collections::HashSet::new();
        for file in copy.lut_files_mut() {
            if let LutSource::Embedded(cube) = &file.cube
                && !saved.insert(cube.sha256.clone())
            {
                file.cube = LutSource::Duplicate(cube.sha256.clone());
            }
        }
        Some(copy)
    }

    pub(crate) fn restore_lut_copies(&mut self) -> std::io::Result<()> {
        let cubes: HashMap<_, _> = self
            .copies()
            .map(|c| (c.sha256.clone(), c.clone()))
            .collect();
        for file in self.lut_files_mut() {
            if let LutSource::Duplicate(hash) = &file.cube {
                let cube = cubes.get(hash).ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, "missing embedded LUT")
                })?;
                file.cube = LutSource::Embedded(cube.clone());
            }
        }
        Ok(())
    }

    /// The caller supplies the trusted folder. Project data cannot select it.
    pub fn resolve_luts(&mut self, root: Option<&Path>) -> Vec<String> {
        let mut cache = HashMap::new();
        let mut warnings = Vec::new();
        for file in self.lut_files_mut() {
            if let LutSource::Linked {
                relative,
                sha256,
                loaded,
            } = &mut file.cube
            {
                let key = (relative.clone(), sha256.clone());
                *loaded = cache
                    .entry(key)
                    .or_insert_with(|| {
                        let result = root
                            .ok_or_else(|| "no LUT folder selected".to_owned())
                            .and_then(|root| read_local(root, relative, Some(sha256)));
                        match result {
                            Ok(cube) => Some(cube),
                            Err(e) => {
                                warnings.push(format!("{relative}: {e}"));
                                None
                            }
                        }
                    })
                    .clone();
            }
        }
        warnings
    }
}

fn write_cube<S: Serializer>(cube: &Cube, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&cube.source)
}

fn read_cube<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<Cube>, D::Error> {
    let source = String::deserialize(deserializer)?;
    Cube::parse(&source)
        .map(Arc::new)
        .map_err(serde::de::Error::custom)
}

type Rgb = [f32; 3];

#[derive(Debug, Error, PartialEq)]
#[error("line {line}: {reason}")]
pub struct CubeError {
    pub line: usize,
    pub reason: &'static str,
}

#[derive(Debug)]
struct Table {
    size: usize,
    min: Rgb,
    max: Rgb,
    rows: Vec<Rgb>,
}

pub struct TableView<'a> {
    pub size: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub rows: &'a [[f32; 3]],
}

#[derive(Debug)]
pub struct Cube {
    source: String,
    sha256: String,
    shaper: Option<Table>,
    lattice: Option<Table>,
}

#[derive(Default)]
struct Header {
    size: [Option<usize>; 2],
    range: [Option<[f32; 2]>; 2],
    min: Option<Rgb>,
    max: Option<Rgb>,
    title: bool,
}

fn numbers<const N: usize>(s: &str) -> Option<[f32; N]> {
    let mut fields = s.split_whitespace();
    let mut out = [0.0; N];
    for x in &mut out {
        *x = fields
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?;
    }
    fields.next().is_none().then_some(out)
}

impl Cube {
    /// Shaper followed by the red-fastest 3D lattice.
    pub fn tables(&self) -> [Option<TableView<'_>>; 2] {
        [self.shaper.as_ref(), self.lattice.as_ref()].map(|t| {
            t.map(|t| TableView {
                size: t.size,
                min: t.min,
                max: t.max,
                rows: &t.rows,
            })
        })
    }

    pub fn parse(text: &str) -> Result<Self, CubeError> {
        if text.len() > 128 * 1024 * 1024 {
            return Err(CubeError {
                line: 1,
                reason: "file exceeds 128 MiB",
            });
        }
        let mut h = Header::default();
        let mut rows = Vec::new();
        let mut line = 0;
        for raw in text.trim_start_matches('\u{feff}').lines() {
            line += 1;
            let err = |reason| CubeError { line, reason };
            let raw = raw.trim();
            if raw.is_empty() || raw.starts_with('#') {
                continue;
            }
            if let Some(title) = raw
                .strip_prefix("TITLE")
                .and_then(|s| s.strip_prefix(char::is_whitespace))
            {
                let valid = title
                    .trim_start()
                    .strip_prefix('"')
                    .and_then(|s| s.split_once('"'))
                    .is_some_and(|(_, rest)| {
                        rest.trim().is_empty() || rest.trim_start().starts_with('#')
                    });
                if !valid || h.title || !rows.is_empty() {
                    return Err(err("invalid or misplaced TITLE"));
                }
                h.title = true;
                continue;
            }
            let data = raw.split('#').next().unwrap().trim();
            let (key, value) = data.split_once(char::is_whitespace).unwrap_or((data, ""));
            if let Some(rgb) = numbers::<3>(data) {
                let expected = h.size[0].unwrap_or(0) + h.size[1].unwrap_or(0).pow(3);
                if rows.len() >= expected {
                    return Err(err("unexpected sample or missing size"));
                }
                rows.push(rgb);
                continue;
            }
            if !rows.is_empty() {
                return Err(err("expected three finite samples"));
            }
            match key {
                "LUT_1D_SIZE" | "LUT_3D_SIZE" => {
                    let i = usize::from(key == "LUT_3D_SIZE");
                    let limit = [65536, 129][i];
                    let n = value
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (2..=limit).contains(n))
                        .ok_or_else(|| err("invalid or unsupported LUT size"))?;
                    if h.size[i].replace(n).is_some() {
                        return Err(err("duplicate LUT size"));
                    }
                }
                "DOMAIN_MIN" | "DOMAIN_MAX" => {
                    let slot = if key == "DOMAIN_MIN" {
                        &mut h.min
                    } else {
                        &mut h.max
                    };
                    if slot
                        .replace(numbers(value).ok_or_else(|| err("invalid RGB domain"))?)
                        .is_some()
                    {
                        return Err(err("duplicate domain"));
                    }
                }
                "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {
                    let i = usize::from(key == "LUT_3D_INPUT_RANGE");
                    let range = numbers(value).ok_or_else(|| err("invalid input range"))?;
                    if h.range[i].replace(range).is_some() {
                        return Err(err("duplicate input range"));
                    }
                }
                _ => return Err(err("unknown directive or invalid sample")),
            }
        }
        let err = |reason| CubeError {
            line: line.max(1),
            reason,
        };
        let split = h.size[0].unwrap_or(0);
        if rows.is_empty() || rows.len() != split + h.size[1].unwrap_or(0).pow(3) {
            return Err(err("missing LUT samples"));
        }
        let table = |i: usize, rows| {
            let Some(size) = h.size[i] else {
                if h.range[i].is_some() {
                    return Err(err("input range without corresponding table"));
                }
                return Ok(None);
            };
            let first = i == 0 || split == 0;
            let (min, max) = if let Some([lo, hi]) = h.range[i] {
                if first && (h.min.is_some() || h.max.is_some()) {
                    return Err(err("ambiguous domain and input range"));
                }
                ([lo; 3], [hi; 3])
            } else if first {
                (h.min.unwrap_or([0.0; 3]), h.max.unwrap_or([1.0; 3]))
            } else {
                ([0.0; 3], [1.0; 3])
            };
            if (0..3).any(|c| min[c] >= max[c]) {
                return Err(err("non-increasing input interval"));
            }
            Ok(Some(Table {
                size,
                min,
                max,
                rows,
            }))
        };
        let lattice = if split == 0 {
            std::mem::take(&mut rows)
        } else {
            rows.split_off(split)
        };
        Ok(Self {
            source: text.to_owned(),
            sha256: fingerprint(text.as_bytes()),
            shaper: table(0, rows)?,
            lattice: table(1, lattice)?,
        })
    }

    /// The caller supplies finite input RGB in the LUT's working space.
    pub fn sample(&self, mut rgb: Rgb) -> Rgb {
        if let Some(t) = &self.shaper {
            let (base, frac) = t.coordinates(rgb);
            rgb = std::array::from_fn(|c| {
                let a = f64::from(t.rows[base[c]][c]);
                let b = f64::from(t.rows[base[c] + 1][c]);
                ((1.0 - frac[c]) * a + frac[c] * b) as f32
            });
        }
        let Some(t) = &self.lattice else { return rgb };
        let (base, frac) = t.coordinates(rgb);
        // Descending fractional coordinates select the containing tetrahedron.
        let mut axes = [0, 1, 2];
        axes.sort_by(|&a, &b| frac[b].total_cmp(&frac[a]));
        let [a, b, c] = axes;
        let stride = [1, t.size, t.size * t.size];
        let first = base[0] + t.size * (base[1] + t.size * base[2]);
        let second = first + stride[a];
        let third = second + stride[b];
        let fourth = third + stride[c];
        std::array::from_fn(|channel| {
            let value = |i: usize| f64::from(t.rows[i][channel]);
            ((1.0 - frac[a]) * value(first)
                + (frac[a] - frac[b]) * value(second)
                + (frac[b] - frac[c]) * value(third)
                + frac[c] * value(fourth)) as f32
        })
    }
}

impl Table {
    fn coordinates(&self, rgb: Rgb) -> ([usize; 3], [f64; 3]) {
        let p: [f64; 3] = std::array::from_fn(|c| {
            let lo = f64::from(self.min[c]);
            let hi = f64::from(self.max[c]);
            (f64::from(rgb[c]).clamp(lo, hi) - lo) / (hi - lo) * (self.size - 1) as f64
        });
        let base = p.map(|x| (x as usize).min(self.size - 2));
        (base, std::array::from_fn(|c| p[c] - base[c] as f64))
    }
}

#[cfg(test)]
#[path = "tests/lut.rs"]
mod tests;

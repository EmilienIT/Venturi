@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> data: array<vec4f>;
@group(0) @binding(2) var<uniform> factors: vec2f; // strength, opacity

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = array(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
    return vec4f(p[i], 0, 1);
}

fn sample_table(rgb: vec3f, header: u32, start: u32) -> vec3f {
    let n = u32(data[header].w);
    if n == 0u { return rgb; }
    let low = data[header].xyz;
    let high = data[header+1u].xyz;
    let p = clamp((rgb-low)/(high-low), vec3f(0), vec3f(1))*f32(n-1u);
    let cell = min(vec3u(p), vec3u(n-2u));
    let f = p-vec3f(cell);
    if header == 0u {
        let i = cell+vec3u(start);
        let a = vec3f(data[i.r].r, data[i.g].g, data[i.b].b);
        let b = vec3f(data[i.r+1u].r, data[i.g+1u].g, data[i.b+1u].b);
        return mix(a,b,f);
    }
    // Sort the fractional coordinates and their strides together.
    var lo = f;
    var step = vec3u(1u,n,n*n);
    if lo.x < lo.y { lo = lo.yxz; step = step.yxz; }
    if lo.y < lo.z { lo = lo.xzy; step = step.xzy; }
    if lo.x < lo.y { lo = lo.yxz; step = step.yxz; }
    let i = start+cell.x+n*(cell.y+n*cell.z);
    let j = i+step.x;
    let k = j+step.y;
    return (1.0-lo.x)*data[i].xyz+(lo.x-lo.y)*data[j].xyz
        +(lo.y-lo.z)*data[k].xyz+lo.z*data[k+step.z].xyz;
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let pixel = textureLoad(source,vec2i(pos.xy),0);
    if pixel.a <= 0.0 { return vec4f(0); }
    let rgb = pixel.rgb / pixel.a;
    let shaped = sample_table(rgb,0u,4u);
    let value = sample_table(shaped,2u,4u+u32(data[0].w));
    return vec4f(mix(rgb,value,factors.x)*pixel.a,pixel.a)*factors.y;
}

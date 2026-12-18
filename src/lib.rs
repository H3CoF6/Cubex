//! Shared puzzle catalog, scene and headless player observations.
pub mod board;
pub mod observation;
pub mod scene;
pub use board::Board;

pub struct CubeSpec {
    pub id: String,
    pub name: String,
    pub size: String,
    /// Lowercase text matched by the puzzle search box.
    pub keywords: String,
}

fn builtin_spec(id: &str, name: &str, size: &str, keywords: &str) -> CubeSpec {
    CubeSpec {
        id: id.into(),
        name: name.into(),
        size: size.into(),
        keywords: format!("{name} {size} {id} {keywords}").to_lowercase(),
    }
}

/// Built-in featured puzzles followed by every pCubes model Cubex can load.
pub fn cubes() -> &'static Vec<CubeSpec> {
    static CUBES: std::sync::OnceLock<Vec<CubeSpec>> = std::sync::OnceLock::new();
    CUBES.get_or_init(|| {
        let mut specs = vec![
            builtin_spec("3x3", "经典三阶", "3 × 3 × 3", "3x3 三阶 classic cube"),
            builtin_spec(
                "puppet",
                "傀儡 1 号",
                "Puppet I · 异形三阶",
                "puppet i puppet 1 异形三阶 傀儡一号 傀儡 1 号 傀儡1号",
            ),
            builtin_spec("wallcube", "Wallcube", "3 × 3 × 4", "3x3x4 pcubes"),
            builtin_spec(
                "bagua",
                "大雁八卦",
                "Bagua · 45°",
                "dayan bagua da yan ba gua 大雁八卦魔方 异形 pcubes",
            ),
            builtin_spec(
                "skewb",
                "斜转魔方",
                "Skewb · 120°",
                "skewb 斜转魔方 异形 pcubes",
            ),
            builtin_spec(
                "pyraminx",
                "金字塔魔方",
                "Pyraminx · 120°",
                "pyraminx 金字塔魔方 异形 pcubes",
            ),
            builtin_spec(
                "megaminx",
                "五魔方",
                "Megaminx · 12 色",
                "megaminx 五魔方 十二面体 异形 pcubes",
            ),
            builtin_spec(
                "mastermorphix",
                "变形金字塔",
                "Mastermorphix · 四面体",
                "mastermorphix morphix 变形金字塔 异形 pcubes",
            ),
            builtin_spec(
                "axis",
                "轴魔方",
                "Axis Cube · 异形三阶",
                "axis cube 轴魔方 异形三阶 pcubes",
            ),
            builtin_spec(
                "mirror",
                "镜面魔方",
                "Mirror Cube · 单色",
                "mirror cube bump 镜面魔方 异形三阶 pcubes",
            ),
            builtin_spec(
                "ghost",
                "鬼魔方",
                "Ghost Cube · 单色",
                "ghost cube 鬼魔方 异形三阶 pcubes",
            ),
            builtin_spec(
                "curvy",
                "曲线直升机",
                "Curvy Copter · 摇移",
                "curvy copter 曲线直升机 直升机魔方 异形 pcubes",
            ),
            builtin_spec(
                "helicopter",
                "直升机魔方",
                "Helicopter Cube · 摇移",
                "helicopter cube 直升机魔方 异形 pcubes",
            ),
        ];
        for (i, entry) in board::catalog_entries().iter().enumerate() {
            specs.push(CubeSpec {
                id: format!("pcubes-{i}"),
                name: entry.name.clone(),
                size: entry.menu.clone(),
                keywords: format!("{} {}", entry.search, entry.source).to_lowercase(),
            });
        }
        specs
    })
}

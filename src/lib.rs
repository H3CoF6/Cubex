//! Shared puzzle catalog, scene and headless player observations.
pub mod agent;
pub mod board;
pub mod mcp;
pub mod observation;
pub mod research;
pub mod scene;
pub use board::Board;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Builtin,
    Cubic,
    OtherCubes,
    OtherForms,
}

impl Category {
    pub fn key(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Cubic => "cubic",
            Self::OtherCubes => "other_cubes",
            Self::OtherForms => "other_forms",
        }
    }

    pub fn label(self, zh: bool) -> &'static str {
        match self {
            Self::Builtin => {
                if zh {
                    "内置"
                } else {
                    "Built-in"
                }
            }
            Self::Cubic => {
                if zh {
                    "立方体"
                } else {
                    "Cubic"
                }
            }
            Self::OtherCubes => {
                if zh {
                    "其他立方体"
                } else {
                    "Other cubes"
                }
            }
            Self::OtherForms => {
                if zh {
                    "其他形状"
                } else {
                    "Other forms"
                }
            }
        }
    }
}

pub struct CubeSpec {
    pub id: String,
    /// Original English name.
    pub name: String,
    /// Simplified Chinese name.
    pub name_zh: String,
    /// English subtitle (shape or size).
    pub size: String,
    /// Chinese subtitle.
    pub size_zh: String,
    /// Lowercase text matched by the puzzle search box (both languages).
    pub keywords: String,
    pub category: Category,
    /// Number of physical parts (pieces) in the puzzle.
    pub part_count: usize,
}

impl CubeSpec {
    pub fn display_name(&self, zh: bool) -> &str {
        if zh { &self.name_zh } else { &self.name }
    }

    pub fn display_size(&self, zh: bool) -> &str {
        if zh { &self.size_zh } else { &self.size }
    }
}

struct Builtin {
    id: &'static str,
    name: &'static str,
    name_zh: &'static str,
    size: &'static str,
    size_zh: &'static str,
    keywords: &'static str,
}

fn builtin_spec(b: Builtin) -> CubeSpec {
    CubeSpec {
        id: b.id.into(),
        name: b.name.into(),
        name_zh: b.name_zh.into(),
        size: b.size.into(),
        size_zh: b.size_zh.into(),
        keywords: format!("{} {} {} {}", b.name, b.name_zh, b.size, b.id).to_lowercase()
            + " "
            + b.keywords,
        category: Category::Builtin,
        part_count: 0,
    }
}

/// Piece counts for every catalog entry, generated from the loaded models.
fn part_counts() -> &'static Vec<usize> {
    static COUNTS: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    COUNTS.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/pcubes_parts.json")).unwrap_or_default()
    })
}

/// Built-in featured puzzles followed by every pCubes model Cubex can load.
pub fn cubes() -> &'static Vec<CubeSpec> {
    static CUBES: std::sync::OnceLock<Vec<CubeSpec>> = std::sync::OnceLock::new();
    CUBES.get_or_init(|| {
        let mut specs = vec![
            builtin_spec(Builtin {
                id: "3x3",
                name: "Classic 3×3",
                name_zh: "经典三阶",
                size: "3 × 3 × 3",
                size_zh: "3 × 3 × 3",
                keywords: "3x3 三阶 classic cube",
            }),
            builtin_spec(Builtin {
                id: "puppet",
                name: "Puppet I",
                name_zh: "傀儡 1 号",
                size: "Puppet I · 3×3 shape mod",
                size_zh: "Puppet I · 异形三阶",
                keywords: "puppet i puppet 1 异形三阶 傀儡一号 傀儡 1 号 傀儡1号",
            }),
            builtin_spec(Builtin {
                id: "wallcube",
                name: "Wallcube",
                name_zh: "Wallcube",
                size: "3 × 3 × 4",
                size_zh: "3 × 3 × 4",
                keywords: "3x3x4 pcubes",
            }),
            builtin_spec(Builtin {
                id: "bagua",
                name: "Dayan Bagua",
                name_zh: "大雁八卦",
                size: "Bagua · 45°",
                size_zh: "八卦 · 45°",
                keywords: "dayan bagua da yan ba gua 大雁八卦魔方 异形 pcubes",
            }),
            builtin_spec(Builtin {
                id: "skewb",
                name: "Skewb",
                name_zh: "斜转魔方",
                size: "Skewb · 120°",
                size_zh: "斜转 · 120°",
                keywords: "skewb 斜转魔方 异形 pcubes",
            }),
            builtin_spec(Builtin {
                id: "pyraminx",
                name: "Pyraminx",
                name_zh: "金字塔魔方",
                size: "Pyraminx · 120°",
                size_zh: "金字塔 · 120°",
                keywords: "pyraminx 金字塔魔方 异形 pcubes",
            }),
            builtin_spec(Builtin {
                id: "megaminx",
                name: "Megaminx",
                name_zh: "五魔方",
                size: "Megaminx · 12 colors",
                size_zh: "五魔方 · 12 色",
                keywords: "pentaminx 十二面体 异形 pcubes",
            }),
            builtin_spec(Builtin {
                id: "mastermorphix",
                name: "Mastermorphix",
                name_zh: "变形金字塔",
                size: "Mastermorphix · Tetrahedron",
                size_zh: "变形金字塔 · 四面体",
                keywords: "morphix mastermorphix 变形金字塔 异形 pcubes",
            }),
            builtin_spec(Builtin {
                id: "axis",
                name: "Axis Cube",
                name_zh: "轴魔方",
                size: "Axis Cube · 3×3 shape mod",
                size_zh: "轴魔方 · 异形三阶",
                keywords: "axis cube 轴魔方 异形三阶 pcubes",
            }),
            builtin_spec(Builtin {
                id: "mirror",
                name: "Mirror Cube",
                name_zh: "镜面魔方",
                size: "Mirror Cube · Monochrome",
                size_zh: "镜面魔方 · 单色",
                keywords: "mirror cube bump 镜面魔方 异形三阶 pcubes",
            }),
            builtin_spec(Builtin {
                id: "ghost",
                name: "Ghost Cube",
                name_zh: "鬼魔方",
                size: "Ghost Cube · Monochrome",
                size_zh: "鬼魔方 · 单色",
                keywords: "ghost cube 鬼魔方 异形三阶 pcubes",
            }),
            builtin_spec(Builtin {
                id: "curvy",
                name: "Curvy Copter",
                name_zh: "曲线直升机",
                size: "Curvy Copter · Jumbling",
                size_zh: "曲线直升机 · 摇移",
                keywords: "curvy copter 曲线直升机 直升机魔方 异形 pcubes",
            }),
            builtin_spec(Builtin {
                id: "helicopter",
                name: "Helicopter Cube",
                name_zh: "直升机魔方",
                size: "Helicopter Cube · Jumbling",
                size_zh: "直升机魔方 · 摇移",
                keywords: "helicopter cube 直升机魔方 异形 pcubes",
            }),
        ];
        let counts = part_counts();
        for (i, entry) in board::catalog_entries().iter().enumerate() {
            let category = match entry.category {
                "cubic" => Category::Cubic,
                "other_cubes" => Category::OtherCubes,
                _ => Category::OtherForms,
            };
            specs.push(CubeSpec {
                id: format!("pcubes-{i}"),
                name: entry.name.clone(),
                name_zh: entry.name_zh.clone(),
                size: entry.menu.clone(),
                size_zh: entry.menu_zh.clone(),
                keywords: format!("{} {}", entry.search, entry.source).to_lowercase(),
                category,
                part_count: 0,
            });
        }
        for (spec, &count) in specs.iter_mut().zip(counts.iter()) {
            spec.part_count = count;
        }
        for entry in board::twistylab_entries() {
            let size = if entry.shape.is_empty() {
                "TwistyLab".to_owned()
            } else {
                format!("TwistyLab · {}", entry.shape)
            };
            specs.push(CubeSpec {
                id: format!("twistylab-{}", entry.gallery),
                name: entry.name.clone(),
                name_zh: entry.name_zh.clone(),
                size: size.clone(),
                size_zh: size,
                keywords: format!(
                    "twistylab {} {} {} {} {}",
                    entry.name, entry.name_zh, entry.shape, entry.author, entry.gallery
                )
                .to_lowercase(),
                category: Category::Builtin,
                part_count: entry.parts,
            });
        }
        let _ = board::catalog_entries();
        specs
    })
}

//! Use the installed product as both the SDK and the test runtime.
//! Installation folder names often retain the version from the first install.
use super::Result;
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    name: String,
    build_number: String,
    data_directory_name: String,
    launch: Vec<Launch>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Launch {
    arch: String,
    java_executable_path: PathBuf,
    boot_class_path_jar_names: Vec<PathBuf>,
    pub additional_jvm_arguments: Vec<String>,
    pub main_class: String,
}

pub(super) struct Ide {
    pub home: PathBuf,
    pub launch: Launch,
    selector: String,
}

fn home() -> PathBuf {
    env::var_os(if cfg!(windows) {
        "USERPROFILE"
    } else {
        "HOME"
    })
    .map(PathBuf::from)
    .unwrap_or_default()
}

fn candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    for root in [
        env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("JetBrains")),
        env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Programs")),
        Some(home().join(".local/share/JetBrains/Toolbox/apps")),
        Some(home().join("Applications")),
        Some(PathBuf::from(if cfg!(target_os = "macos") {
            "/Applications"
        } else {
            "/opt"
        })),
    ]
    .into_iter()
    .flatten()
    {
        if let Ok(entries) = fs::read_dir(root) {
            dirs.extend(entries.flatten().map(|e| e.path()));
        }
    }

    dirs
}

fn read_product(dir: &Path) -> Option<(PathBuf, Product)> {
    let path = if dir.join("Contents").is_dir() {
        dir.join("Contents")
    } else {
        dir.to_owned()
    };

    if !path.join("lib/intellij.platform.lsp.jar").is_file() {
        return None;
    }

    let bytes = fs::read(path.join("product-info.json"))
        .or_else(|_| fs::read(path.join("Resources/product-info.json")))
        .ok()?;

    Some((path, serde_json::from_slice(&bytes).ok()?))
}

impl Ide {
    pub fn find(request: Option<PathBuf>) -> Result<Self> {
        let request = request.or_else(|| env::var_os("MILLRACE_IDE").map(PathBuf::from));
        let explicit = request.as_ref().is_some_and(|p| p.is_dir());

        let paths = if explicit {
            request.clone().into_iter().collect()
        } else {
            candidates()
        };

        let mut choices = Vec::new();

        for dir in paths {
            let Some((path, product)) = read_product(&dir) else {
                continue;
            };

            let name = product.name.to_lowercase().replace(' ', "");

            if !explicit
                && request.as_ref().is_some_and(|p| {
                    let requested = p.to_string_lossy().to_lowercase().replace(' ', "");

                    !(name.starts_with(&requested) || (requested == "idea" && name.starts_with("intellijidea")))
                })
            {
                continue;
            }

            let build = product
                .build_number
                .split('.')
                .filter_map(|s| s.parse::<u32>().ok())
                .collect::<Vec<_>>();

            if build.first().copied().unwrap_or_default() >= 262 {
                choices.push((name, build, path, product));
            }
        }

        choices.sort_by(|a, b| {
            let rank = |n: &str| match n {
                "pycharm" => 0,
                "rustrover" => 1,
                _ => 2,
            };

            rank(&a.0).cmp(&rank(&b.0)).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2))
        });

        let (_, _, home, product) = choices
            .into_iter()
            .next()
            .ok_or("No matching JetBrains IDE with LSP (2026.2+). Pass --ide <installation directory>.")?;

        let arch = if cfg!(target_arch = "x86_64") {
            "amd64"
        } else {
            env::consts::ARCH
        };

        let launch = product
            .launch
            .into_iter()
            .find(|l| l.arch == arch || l.arch == env::consts::ARCH)
            .ok_or("The IDE architecture does not match the host")?;

        eprintln!("Using {} {} at {}", product.name, product.build_number, home.display());

        Ok(Self {
            home: std::path::absolute(home)?,
            launch,
            selector: product.data_directory_name,
        })
    }

    pub fn java(&self) -> PathBuf {
        self.home.join(&self.launch.java_executable_path)
    }

    pub fn classpath(&self) -> Result<String> {
        let paths = self
            .launch
            .boot_class_path_jar_names
            .iter()
            .map(|p| self.home.join("lib").join(p));

        Ok(env::join_paths(paths)?.into_string().map_err(|_| "IDE path must be Unicode")?)
    }

    pub fn plugins(&self) -> Result<PathBuf> {
        if !self
            .selector
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            || self.selector.starts_with('.')
            || self.selector.is_empty()
        {
            return Err("Invalid IDE profile directory name".into());
        }

        let dir = if cfg!(windows) {
            PathBuf::from(env::var_os("APPDATA").ok_or("APPDATA is missing")?).join("JetBrains")
        } else if cfg!(target_os = "macos") {
            home().join("Library/Application Support/JetBrains")
        } else {
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".local/share"))
                .join("JetBrains")
        };

        let dir = dir.join(&self.selector);

        Ok(if cfg!(windows) || cfg!(target_os = "macos") {
            dir.join("plugins")
        } else {
            dir
        })
    }
}

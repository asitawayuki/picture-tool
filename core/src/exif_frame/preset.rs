use super::ExifFrameConfig;
use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};

/// バンドルプリセット。
///
/// **デフォルト値の単一の真実は `ExifFrameConfig::default()` である**（S4-M4）。
/// 以前は同じ内容が `assets/presets/default.json` にも書かれており、
/// 片方だけ更新される事故を待っている状態だった。JSON を持たないことで
/// 「プリセットが見つからないときは Rust の Default にフォールバックする」
/// という CLI の挙動（`cli/src/main.rs`）とも定義上ズレなくなる。
pub fn load_bundled_presets() -> Vec<ExifFrameConfig> {
    vec![ExifFrameConfig::default()]
}

/// ユーザープリセットディレクトリから読み込み
pub fn load_user_presets(presets_dir: &Path) -> Vec<ExifFrameConfig> {
    let mut presets = Vec::new();
    if let Ok(entries) = fs::read_dir(presets_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json")
                && let Ok(data) = fs::read_to_string(&path)
                && let Ok(config) = serde_json::from_str::<ExifFrameConfig>(&data)
            {
                presets.push(config);
            }
        }
    }
    presets
}

/// 全プリセット一覧（バンドル + ユーザー、ユーザー側が優先）
pub fn list_all_presets(user_presets_dir: Option<&Path>) -> Vec<ExifFrameConfig> {
    let bundled = load_bundled_presets();
    let user = user_presets_dir.map(load_user_presets).unwrap_or_default();

    let mut result = bundled;
    for u in user {
        if let Some(pos) = result.iter().position(|b| b.name == u.name) {
            result[pos] = u;
        } else {
            result.push(u);
        }
    }
    result
}

/// プリセットを保存（同名は上書き）
///
/// 同じファイルになる別の名前のプリセットがあれば、上書きせずに断る。`replacing` は改名の元の名前で、
/// その 1 つだけは上書きしてよい
pub fn save_preset(
    presets_dir: &Path,
    config: &ExifFrameConfig,
    replacing: Option<&str>,
) -> Result<()> {
    fs::create_dir_all(presets_dir)?;
    let path = preset_path(presets_dir, &config.name);
    if let Some(existing) = name_in(&path)
        && existing != config.name
        && Some(existing.as_str()) != replacing
    {
        anyhow::bail!(
            "「{}」は「{existing}」と同じファイル名になるため保存できません。別の名前にしてください",
            config.name
        );
    }
    let json = serde_json::to_string_pretty(config)?;
    fs::write(path, json)?;
    Ok(())
}

/// プリセットを削除
///
/// 別の名前が同じファイルになることがある（[`preset_path`]）ので、中身の名前が違えば消さない。
/// 改名（新しい名前で保存 → 古い名前を削除）が、保存したばかりのファイルを消さないため
pub fn delete_preset(presets_dir: &Path, name: &str) -> Result<()> {
    let path = preset_path(presets_dir, name);
    let holds_another = name_in(&path).is_some_and(|existing| existing != name);
    if path.exists() && !holds_another {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// プリセットの保存先。使えない文字は `_` にするので、別の名前が同じファイルになりうる
/// （大文字小文字を区別しないファイルシステムでは `Film` と `film` も）
fn preset_path(presets_dir: &Path, name: &str) -> PathBuf {
    presets_dir.join(format!("{}.json", sanitize_filename(name)))
}

/// ファイルに入っているプリセットの名前。無い・読めないなら `None`
fn name_in(path: &Path) -> Option<String> {
    let data = fs::read_to_string(path).ok()?;
    let config: ExifFrameConfig = serde_json::from_str(&data).ok()?;
    Some(config.name)
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn load_bundled_presets_test() {
        let presets = load_bundled_presets();
        assert!(!presets.is_empty());
        assert!(presets.iter().any(|p| p.name == "default"));
    }

    #[test]
    fn save_and_load_user_preset() {
        let dir = TempDir::new().unwrap();
        let config = ExifFrameConfig::default();
        save_preset(dir.path(), &config, None).unwrap();
        let loaded = load_user_presets(dir.path());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "default");
    }

    #[test]
    fn save_preset_overwrites_existing() {
        let dir = TempDir::new().unwrap();
        let mut config = ExifFrameConfig::default();
        save_preset(dir.path(), &config, None).unwrap();
        config.custom_text = "updated".to_string();
        save_preset(dir.path(), &config, None).unwrap();
        let loaded = load_user_presets(dir.path());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].custom_text, "updated");
    }

    #[test]
    fn delete_user_preset_test() {
        let dir = TempDir::new().unwrap();
        let config = ExifFrameConfig::default();
        save_preset(dir.path(), &config, None).unwrap();
        delete_preset(dir.path(), "default").unwrap();
        let loaded = load_user_presets(dir.path());
        assert!(loaded.is_empty());
    }

    #[test]
    fn list_all_presets_merges_bundled_and_user() {
        let dir = TempDir::new().unwrap();
        let user_preset = ExifFrameConfig {
            name: "my_custom".to_string(),
            ..Default::default()
        };
        save_preset(dir.path(), &user_preset, None).unwrap();
        let all = list_all_presets(Some(dir.path()));
        assert!(all.iter().any(|p| p.name == "default"));
        assert!(all.iter().any(|p| p.name == "my_custom"));
    }

    /// `my preset` と `my_preset` は同じファイルになる。改名は「新しい名前で保存 → 古い名前を削除」なので、
    /// 名前だけを見て消すと、保存したばかりのプリセットが消える
    #[test]
    fn deleting_the_old_name_after_a_rename_keeps_the_renamed_preset() {
        let dir = TempDir::new().unwrap();
        let mut config = ExifFrameConfig {
            name: "my preset".to_string(),
            ..Default::default()
        };
        save_preset(dir.path(), &config, None).unwrap();
        config.name = "my_preset".to_string();
        save_preset(dir.path(), &config, Some("my preset")).unwrap();
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "前提: 2 つの名前が同じファイルになる"
        );

        delete_preset(dir.path(), "my preset").unwrap();
        let names: Vec<_> = load_user_presets(dir.path())
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["my_preset"]);
    }

    /// 別々に作った 2 つが同じファイルになると、後の保存が前を黙って消す
    #[test]
    fn a_name_that_would_overwrite_another_preset_is_refused() {
        let dir = TempDir::new().unwrap();
        let first = ExifFrameConfig {
            name: "my preset".to_string(),
            custom_text: "first".to_string(),
            ..Default::default()
        };
        save_preset(dir.path(), &first, None).unwrap();
        let second = ExifFrameConfig {
            name: "my_preset".to_string(),
            ..Default::default()
        };
        // 無関係なプリセットの改名でも同じ
        for replacing in [None, Some("other")] {
            let error = save_preset(dir.path(), &second, replacing).unwrap_err();
            assert!(error.to_string().contains("「my preset」と同じ"), "{error}");
        }
        let kept = load_user_presets(dir.path());
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (kept[0].name.as_str(), kept[0].custom_text.as_str()),
            ("my preset", "first")
        );
    }
}

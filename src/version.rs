// Version management: bump the version file and copy the new version into the
// manifests of the project's ecosystems (Cargo, npm, Python, Gradle, Maven,
// Helm). Every updater edits the file as text, so formatting, key order and
// comments stay as they were, and returns the files it changed for staging.

use std::path::Path;
use std::process::Command;
use tracing::{debug, info};

pub fn increment_version(version: &str) -> Result<String, Box<dyn std::error::Error>> {
    let parts: Vec<&str> = version.trim().split('.').collect();
    if parts.is_empty() {
        return Err("Invalid version format".into());
    }

    let mut new_parts: Vec<String> = parts.iter().map(|&s| s.to_string()).collect();
    let last_idx = new_parts.len() - 1;

    if let Ok(mut num) = new_parts[last_idx].parse::<u32>() {
        num += 1;
        new_parts[last_idx] = num.to_string();
        Ok(new_parts.join("."))
    } else {
        Err("Invalid version number".into())
    }
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("Failed to read {}: {}", path, e))
}

fn write(path: &str, content: &str) -> Result<(), String> {
    std::fs::write(path, content).map_err(|e| format!("Failed to write {}: {}", path, e))
}

/// An updater: takes the new version, returns the files it changed.
pub type VersionSync = fn(&str) -> Result<Vec<String>, String>;

fn exists(path: &str) -> bool {
    Path::new(path).is_file()
}

/// Increments the version in the version file. A trailing newline is kept.
pub fn update_version_file(file_path: &str) -> Result<(), String> {
    let content = read(file_path)?;
    debug!("Incrementing version from: {}", content.trim());
    let new_version = increment_version(&content)
        .map_err(|e| format!("Failed to increment version in {}: {}", file_path, e))?;
    let newline = if content.ends_with('\n') { "\n" } else { "" };
    write(file_path, &format!("{}{}", new_version, newline))?;
    info!("Updated version file {} to {}", file_path, new_version);
    Ok(())
}

/// Replaces the value of a key = value line, keeping the rest of the line.
/// seps: the characters allowed between key and value. bare: also accept a
/// quoted value right after the key (Groovy's version '1.0'). quoted: only a
/// quoted value counts; otherwise an unquoted one is replaced too.
fn replace_value(line: &str, key: &str, seps: &str, bare: bool, quoted: bool, version: &str) -> Option<String> {
    let body = line.trim_end_matches(['\r', '\n']);
    let eol = &line[body.len()..];
    let indent = body.len() - body.trim_start().len();
    let after_key = body[indent..].strip_prefix(key)?;
    let gap = after_key.len() - after_key.trim_start().len();
    let mut rest = &after_key[gap..];
    match rest.chars().next() {
        Some(c) if seps.contains(c) => {
            rest = &rest[c.len_utf8()..];
        }
        Some('"') | Some('\'') if bare && gap > 0 => {}
        _ => return None,
    }
    let value_at = body.len() - rest.trim_start().len();
    let value = &body[value_at..];
    let (start, end) = match value.chars().next() {
        Some(q @ ('"' | '\'')) => {
            let close = value[1..].find(q)?;
            (value_at + 1, value_at + 1 + close)
        }
        _ if quoted => return None,
        _ => {
            if value.starts_with("attr:") || value.starts_with("file:") {
                return None;
            }
            let len = value.find(" #").unwrap_or(value.len());
            (value_at, value_at + value[..len].trim_end().len())
        }
    };
    Some(format!("{}{}{}{}", &body[..start], version, &body[end..], eol))
}

/// The section a TOML or INI header line opens, as "tool.poetry" for
/// [tool.poetry] and "bin" for [[bin]].
fn section_name(line: &str) -> Option<String> {
    let t = line.trim_start().strip_prefix('[')?.trim_start_matches('[');
    Some(t[..t.find(']')?].trim().to_string())
}

/// Sets the first key in one of the sections (TOML or INI). None when no
/// section holds that key with a literal value.
fn set_in_sections(content: &str, sections: &[&str], key: &str, seps: &str, quoted: bool, version: &str) -> Option<String> {
    let mut section = String::new();
    let mut out = String::with_capacity(content.len() + version.len());
    let mut done = false;
    for line in content.split_inclusive('\n') {
        if let Some(name) = section_name(line) {
            section = name;
        } else if !done && sections.contains(&section.as_str()) {
            if let Some(new_line) = replace_value(line, key, seps, false, quoted, version) {
                out.push_str(&new_line);
                done = true;
                continue;
            }
        }
        out.push_str(line);
    }
    done.then_some(out)
}

/// Sets the first line that matches; top_level keeps to unindented lines.
fn set_first_line(content: &str, key: &str, seps: &str, bare: bool, quoted: bool, top_level: bool, version: &str) -> Option<String> {
    let mut out = String::with_capacity(content.len() + version.len());
    let mut done = false;
    for line in content.split_inclusive('\n') {
        if !done && !(top_level && line.starts_with([' ', '\t'])) {
            if let Some(new_line) = replace_value(line, key, seps, bare, quoted, version) {
                out.push_str(&new_line);
                done = true;
                continue;
            }
        }
        out.push_str(line);
    }
    done.then_some(out)
}

/// Updates Cargo.toml ([package] or [workspace.package]) and, when there is a
/// Cargo.lock, the lock entries of this workspace's own packages.
pub fn update_cargo_version(version: &str) -> Result<Vec<String>, String> {
    let toml = read("Cargo.toml")?;
    let new = set_in_sections(&toml, &["package", "workspace.package"], "version", "=", true, version)
        .ok_or("Cargo.toml has no version in [package] or [workspace.package]")?;
    write("Cargo.toml", &new)?;
    let mut changed = vec!["Cargo.toml".to_string()];
    if exists("Cargo.lock") {
        sync_cargo_lock()?;
        changed.push("Cargo.lock".to_string());
    }
    Ok(changed)
}

/// cargo update --workspace rewrites only the workspace's own entries; offline
/// first, so a version bump does not need the network.
fn sync_cargo_lock() -> Result<(), String> {
    let mut last_error = String::new();
    for offline in [true, false] {
        let mut cmd = Command::new("cargo");
        cmd.args(["update", "--workspace"]);
        if offline {
            cmd.arg("--offline");
        }
        let output = cmd
            .output()
            .map_err(|e| format!("Failed to run cargo update: {}", e))?;
        if output.status.success() {
            return Ok(());
        }
        last_error = String::from_utf8_lossy(&output.stderr).trim().to_string();
    }
    Err(format!("Failed to update Cargo.lock: {}", last_error))
}

/// Updates package.json and, when present, package-lock.json or
/// npm-shrinkwrap.json (their top-level version and packages[""].version).
pub fn update_npm_version(version: &str) -> Result<Vec<String>, String> {
    let pkg = read("package.json")?;
    serde_json::from_str::<serde_json::Value>(&pkg)
        .map_err(|e| format!("Failed to parse package.json: {}", e))?;
    let new = set_json_string(&pkg, &["version"], version)
        .ok_or("package.json has no top-level \"version\" string")?;
    write("package.json", &new)?;
    let mut changed = vec!["package.json".to_string()];

    for lock in ["package-lock.json", "npm-shrinkwrap.json"] {
        if !exists(lock) {
            continue;
        }
        let mut text = read(lock)?;
        serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|e| format!("Failed to parse {}: {}", lock, e))?;
        let mut touched = false;
        for path in [&["version"][..], &["packages", "", "version"][..]] {
            if let Some(new) = set_json_string(&text, path, version) {
                text = new;
                touched = true;
            }
        }
        if touched {
            write(lock, &text)?;
            changed.push(lock.to_string());
        }
    }
    Ok(changed)
}

/// Updates every Python manifest with a literal version: pyproject.toml
/// ([project] or [tool.poetry]), setup.cfg ([metadata]) and setup.py.
pub fn update_python_version(version: &str) -> Result<Vec<String>, String> {
    let mut changed = Vec::new();
    if exists("pyproject.toml") {
        let text = read("pyproject.toml")?;
        if let Some(new) = set_in_sections(&text, &["project", "tool.poetry"], "version", "=", true, version) {
            write("pyproject.toml", &new)?;
            changed.push("pyproject.toml".to_string());
        }
    }
    if exists("setup.cfg") {
        let text = read("setup.cfg")?;
        if let Some(new) = set_in_sections(&text, &["metadata"], "version", "=:", false, version) {
            write("setup.cfg", &new)?;
            changed.push("setup.cfg".to_string());
        }
    }
    if exists("setup.py") {
        let text = read("setup.py")?;
        if let Some(new) = set_setup_py(&text, version) {
            write("setup.py", &new)?;
            changed.push("setup.py".to_string());
        }
    }
    if changed.is_empty() {
        return Err("No literal version found in pyproject.toml, setup.cfg or setup.py".to_string());
    }
    Ok(changed)
}

/// The first version="..." keyword argument in setup.py.
fn set_setup_py(text: &str, version: &str) -> Option<String> {
    let re = regex::Regex::new(r#"\bversion\s*=\s*(?:"([^"\n]*)"|'([^'\n]*)')"#).ok()?;
    let caps = re.captures(text)?;
    let m = caps.get(1).or_else(|| caps.get(2))?;
    Some(format!("{}{}{}", &text[..m.start()], version, &text[m.end()..]))
}

/// Updates gradle.properties (version=...) or, without one, the first
/// version assignment in build.gradle.kts or build.gradle.
pub fn update_gradle_version(version: &str) -> Result<Vec<String>, String> {
    if exists("gradle.properties") {
        let text = read("gradle.properties")?;
        if let Some(new) = set_first_line(&text, "version", "=:", false, false, false, version) {
            write("gradle.properties", &new)?;
            return Ok(vec!["gradle.properties".to_string()]);
        }
    }
    for file in ["build.gradle.kts", "build.gradle"] {
        if exists(file) {
            let text = read(file)?;
            if let Some(new) = set_first_line(&text, "version", "=", true, true, false, version) {
                write(file, &new)?;
                return Ok(vec![file.to_string()]);
            }
        }
    }
    Err("No version found in gradle.properties, build.gradle.kts or build.gradle".to_string())
}

/// Updates the project's own version in pom.xml, or the property it points
/// to, as <revision> for <version>${revision}</version>.
pub fn update_maven_version(version: &str) -> Result<Vec<String>, String> {
    let text = read("pom.xml")?;
    let (start, end) = xml_text_span(&text, &["project", "version"])
        .ok_or("pom.xml has no <version> of its own (it may take the parent's)")?;
    let current = &text[start..end];
    let (start, end) = match current.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        Some(property) => xml_text_span(&text, &["project", "properties", property]).ok_or_else(|| {
            format!("pom.xml takes its version from ${{{}}}, but <properties> has no <{}>", property, property)
        })?,
        None => (start, end),
    };
    write("pom.xml", &format!("{}{}{}", &text[..start], version, &text[end..]))?;
    Ok(vec!["pom.xml".to_string()])
}

/// Updates version and appVersion in Chart.yaml, or in charts/*/Chart.yaml
/// when the project root has no chart.
pub fn update_helm_version(version: &str) -> Result<Vec<String>, String> {
    let charts: Vec<String> = if exists("Chart.yaml") {
        vec!["Chart.yaml".to_string()]
    } else {
        let mut found: Vec<String> = glob::glob("charts/*/Chart.yaml")
            .map_err(|e| e.to_string())?
            .filter_map(|p| p.ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .collect();
        found.sort();
        found
    };
    if charts.is_empty() {
        return Err("No Chart.yaml in this directory or in charts/*/".to_string());
    }
    for chart in &charts {
        let text = read(chart)?;
        let mut new = set_first_line(&text, "version", ":", false, false, true, version)
            .ok_or_else(|| format!("{} has no top-level version", chart))?;
        if let Some(with_app) = set_first_line(&new, "appVersion", ":", false, false, true, version) {
            new = with_app;
        }
        write(chart, &new)?;
    }
    Ok(charts)
}

/// Byte range of the text inside the element at path (from the root), trimmed.
fn xml_text_span(text: &str, path: &[&str]) -> Option<(usize, usize)> {
    let (target, parents) = path.split_last()?;
    let mut stack: Vec<&str> = Vec::new();
    let mut i = 0;
    'tags: while let Some(offset) = text[i..].find('<') {
        let start = i + offset;
        let rest = &text[start..];
        for (open, close) in [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>"), ("<!", ">")] {
            if rest.starts_with(open) {
                i = start + rest.find(close)? + close.len();
                continue 'tags;
            }
        }
        let end = start + rest.find('>')?;
        let tag = &text[start + 1..end];
        i = end + 1;
        if tag.starts_with('/') {
            stack.pop();
            continue;
        }
        if tag.ends_with('/') {
            continue;
        }
        let name = tag.split(char::is_whitespace).next()?;
        if name == *target && stack == parents {
            let inner_end = i + text[i..].find(&format!("</{}", name))?;
            let inner = &text[i..inner_end];
            let lead = inner.len() - inner.trim_start().len();
            return Some((i + lead, i + lead + inner.trim().len()));
        }
        stack.push(name);
    }
    None
}

/// Sets the string at path in a JSON text, leaving the rest as it was.
fn set_json_string(text: &str, path: &[&str], value: &str) -> Option<String> {
    let mut i = 0;
    match walk_json(text.as_bytes(), &mut i, Some(path))? {
        Walk::Found(start, end) => Some(format!("{}{}{}", &text[..start], value, &text[end..])),
        Walk::Done => None,
    }
}

enum Walk {
    Found(usize, usize),
    Done,
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && b[*i].is_ascii_whitespace() {
        *i += 1;
    }
}

/// Reads a JSON string at the opening quote; returns its inner byte range.
fn read_json_string(b: &[u8], i: &mut usize) -> Option<(usize, usize)> {
    if b.get(*i) != Some(&b'"') {
        return None;
    }
    let start = *i + 1;
    let mut j = start;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => {
                *i = j + 1;
                return Some((start, j));
            }
            _ => j += 1,
        }
    }
    None
}

/// Walks one JSON value. path: the keys still to follow (Some(&[]) means this
/// value is the target), or None when the value is only skipped. None back
/// means the text is not valid JSON.
fn walk_json(b: &[u8], i: &mut usize, path: Option<&[&str]>) -> Option<Walk> {
    skip_ws(b, i);
    match *b.get(*i)? {
        b'"' => {
            let (start, end) = read_json_string(b, i)?;
            if path.is_some_and(|p| p.is_empty()) {
                return Some(Walk::Found(start, end));
            }
            Some(Walk::Done)
        }
        b'{' => {
            *i += 1;
            loop {
                skip_ws(b, i);
                match *b.get(*i)? {
                    b'}' => {
                        *i += 1;
                        return Some(Walk::Done);
                    }
                    b',' => {
                        *i += 1;
                        continue;
                    }
                    _ => {}
                }
                let (ks, ke) = read_json_string(b, i)?;
                skip_ws(b, i);
                if *b.get(*i)? != b':' {
                    return None;
                }
                *i += 1;
                let child = match path {
                    Some(p) if !p.is_empty() && &b[ks..ke] == p[0].as_bytes() => Some(&p[1..]),
                    _ => None,
                };
                if let Walk::Found(start, end) = walk_json(b, i, child)? {
                    return Some(Walk::Found(start, end));
                }
            }
        }
        b'[' => {
            *i += 1;
            loop {
                skip_ws(b, i);
                match *b.get(*i)? {
                    b']' => {
                        *i += 1;
                        return Some(Walk::Done);
                    }
                    b',' => {
                        *i += 1;
                        continue;
                    }
                    _ => {}
                }
                walk_json(b, i, None)?;
            }
        }
        _ => {
            let start = *i;
            while *i < b.len() && !matches!(b[*i], b',' | b'}' | b']') && !b[*i].is_ascii_whitespace() {
                *i += 1;
            }
            (*i > start).then_some(Walk::Done)
        }
    }
}

pub fn update_github_version(version: &str) -> Result<(), String> {
    // Check if tag exists
    let check_tag = Command::new("git")
        .args(["tag", "-l", &format!("v{}", version)])
        .output()
        .map_err(|e| format!("Failed to check tag: {}", e))?;
    
    let tag_exists = !String::from_utf8_lossy(&check_tag.stdout).trim().is_empty();

    if tag_exists {
        eprintln!("Tag v{} already exists; it was not moved.", version);
        return Ok(());
    }

    // Create new tag
    let create_tag = Command::new("git")
        .args(["tag", "-a", &format!("v{}", version), "-m", &format!("Release v{}", version)])
        .output()
        .map_err(|e| format!("Failed to create tag: {}", e))?;

    if !create_tag.status.success() {
        return Err(String::from_utf8_lossy(&create_tag.stderr).to_string());
    }

    // Push new tag
    let push_tag = Command::new("git")
        .args(["push", "origin", &format!("v{}", version)])
        .output()
        .map_err(|e| format!("Failed to push tag: {}", e))?;

    if !push_tag.status.success() {
        return Err(String::from_utf8_lossy(&push_tag.stderr).to_string());
    }

    Ok(())
}

pub fn get_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_toml_keeps_dependencies_and_layout() {
        let toml = "[package]\nname = \"demo\"\nversion = \"0.1.0\" # bump me\nedition = \"2021\"\n\n[dependencies]\nserde = { version = \"1\" }\n";
        let out = set_in_sections(toml, &["package", "workspace.package"], "version", "=", true, "0.2.0").unwrap();
        assert_eq!(out, toml.replace("0.1.0", "0.2.0"));

        let ws = "[package]\nname = \"demo\"\nversion.workspace = true\n\n[workspace.package]\nversion = '1.0.0'\n";
        let out = set_in_sections(ws, &["package", "workspace.package"], "version", "=", true, "1.0.1").unwrap();
        assert!(out.contains("version.workspace = true") && out.contains("version = '1.0.1'"));

        assert!(set_in_sections("[dependencies]\nversion = \"1\"\n", &["package"], "version", "=", true, "2").is_none());
    }

    #[test]
    fn json_keeps_key_order_and_skips_nested_versions() {
        let pkg = "{\n  \"name\": \"demo\",\n  \"engines\": { \"version\": \"x\" },\n  \"version\": \"1.0.0\",\n  \"a\": [1, {\"version\": \"y\"}]\n}\n";
        let out = set_json_string(pkg, &["version"], "1.0.1").unwrap();
        assert_eq!(out, pkg.replace("\"1.0.0\"", "\"1.0.1\""));

        let lock = "{\"name\":\"demo\",\"version\":\"1.0.0\",\"packages\":{\"\":{\"name\":\"demo\",\"version\":\"1.0.0\"},\"node_modules/x\":{\"version\":\"9.9.9\"}}}";
        let out = set_json_string(lock, &["packages", "", "version"], "2.0.0").unwrap();
        assert!(out.contains("{\"name\":\"demo\",\"version\":\"2.0.0\"}") && out.contains("\"version\":\"9.9.9\""));
        assert!(out.starts_with("{\"name\":\"demo\",\"version\":\"1.0.0\""));

        assert!(set_json_string("{\"name\": \"x\"}", &["version"], "1").is_none());
        assert!(set_json_string("{\"version\": 3}", &["version"], "1").is_none());
    }

    #[test]
    fn python_manifests() {
        let pyproject = "[build-system]\nrequires = [\"hatchling\"]\n\n[project]\nname = \"demo\"\nversion = \"0.3.0\"\n";
        let out = set_in_sections(pyproject, &["project", "tool.poetry"], "version", "=", true, "0.4.0").unwrap();
        assert!(out.ends_with("version = \"0.4.0\"\n"));
        let dynamic = "[project]\nname = \"demo\"\ndynamic = [\"version\"]\n";
        assert!(set_in_sections(dynamic, &["project", "tool.poetry"], "version", "=", true, "1").is_none());

        let cfg = "[metadata]\nname = demo\nversion = 1.2.3\n";
        let out = set_in_sections(cfg, &["metadata"], "version", "=:", false, "1.2.4").unwrap();
        assert_eq!(out, "[metadata]\nname = demo\nversion = 1.2.4\n");
        assert!(set_in_sections("[metadata]\nversion = attr: demo.__version__\n", &["metadata"], "version", "=:", false, "1").is_none());

        let setup = "setup(\n    name='demo',\n    python_requires='>=3.8',\n    version='0.0.9',\n)\n";
        assert_eq!(set_setup_py(setup, "0.1.0").unwrap(), setup.replace("0.0.9", "0.1.0"));
        assert!(set_setup_py("__version__ = \"1\"\nsetup(version=get_version())\n", "2").is_none());
    }

    #[test]
    fn gradle_files() {
        let props = "org.gradle.jvmargs=-Xmx2g\nversion=1.0.0\r\n";
        assert_eq!(set_first_line(props, "version", "=:", false, false, false, "1.0.1").unwrap(), "org.gradle.jvmargs=-Xmx2g\nversion=1.0.1\r\n");

        let groovy = "plugins { id 'java' }\ngroup 'com.example'\nversion '1.0-SNAPSHOT'\n";
        assert!(set_first_line(groovy, "version", "=", true, true, false, "1.1").unwrap().contains("version '1.1'"));
        let kts = "group = \"com.example\"\nversionCode = 3\nversion = \"2.0.0\"\n";
        let out = set_first_line(kts, "version", "=", true, true, false, "2.0.1").unwrap();
        assert!(out.contains("versionCode = 3") && out.contains("version = \"2.0.1\""));
    }

    #[test]
    fn maven_project_version_only() {
        let pom = "<?xml version=\"1.0\"?>\n<!-- <version>0</version> -->\n<project>\n  <parent>\n    <version>9.9</version>\n  </parent>\n  <dependencies><dependency><version>5.0</version></dependency></dependencies>\n  <version>\n    1.4.0\n  </version>\n  <properties><revision>2.0</revision></properties>\n</project>\n";
        let (s, e) = xml_text_span(pom, &["project", "version"]).unwrap();
        assert_eq!(&pom[s..e], "1.4.0");
        let (s, e) = xml_text_span(pom, &["project", "properties", "revision"]).unwrap();
        assert_eq!(&pom[s..e], "2.0");
        assert!(xml_text_span("<project><parent><version>1</version></parent></project>", &["project", "version"]).is_none());
    }

    #[test]
    fn helm_top_level_keys() {
        let chart = "apiVersion: v2\nname: demo\nversion: 0.1.0 # chart\nappVersion: \"0.1.0\"\ndependencies:\n  - name: redis\n    version: 17.0.0\n";
        let out = set_first_line(chart, "version", ":", false, false, true, "0.2.0").unwrap();
        let out = set_first_line(&out, "appVersion", ":", false, false, true, "0.2.0").unwrap();
        assert_eq!(out, "apiVersion: v2\nname: demo\nversion: 0.2.0 # chart\nappVersion: \"0.2.0\"\ndependencies:\n  - name: redis\n    version: 17.0.0\n");
    }

    #[test]
    fn increments_last_number() {
        assert_eq!(increment_version("1.2.3\n").unwrap(), "1.2.4");
        assert!(increment_version("1.2.x").is_err());
    }
}

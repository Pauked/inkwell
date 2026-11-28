//! End-to-end runs of the binary: `--config` handling and repeatable output
//! over the invented inputs in `demo/`, which showcase screenshots.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DEMO_CLIPPINGS: &str = "demo/My Clippings.txt";
const DEMO_NOTEBOOK: &str = "demo/Tidewater Methods - Notebook.html";

/// A fresh, empty scratch directory per test, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("inkwell-{name}-{}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn repo_file(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

/// Run inkwell in `cwd` with HOME pointed into the scratch dir, so no real
/// user config is read or auto-created.
fn inkwell(cwd: &Path, args: &[&Path]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_inkwell"))
        .current_dir(cwd)
        .env("HOME", cwd)
        .args(args)
        .output()?)
}

fn succeed(output: Output) -> Result<Output> {
    if !output.status.success() {
        bail!(
            "inkwell failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output)
}

fn write_config(path: &Path, export_folder: &Path, extra: &str) -> Result<()> {
    let contents = format!(
        "default_export_folder = {:?}\n{extra}",
        export_folder.display().to_string()
    );
    Ok(fs::write(path, contents)?)
}

/// File names in `dir`, sorted.
fn note_names(dir: &Path) -> Result<Vec<String>> {
    let mut names = fs::read_dir(dir)
        .with_context(|| format!("reading {dir:?}"))?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

#[test]
fn given_config_wins_over_local_config_toml() -> Result<()> {
    let scratch = Scratch::new("config-wins")?;
    let cwd = scratch.path();
    let local_notes = cwd.join("local-notes");
    let given_notes = cwd.join("given-notes");
    write_config(&cwd.join("config.toml"), &local_notes, "")?;
    let given = cwd.join("given.toml");
    write_config(&given, &given_notes, "")?;

    succeed(inkwell(
        cwd,
        &[Path::new("--config"), &given, &repo_file(DEMO_NOTEBOOK)],
    )?)?;

    assert_eq!(
        note_names(&given_notes)?,
        ["Imogen Hale - Tidewater Methods_ Notes on Patient Work.md"]
    );
    assert!(!local_notes.exists());
    Ok(())
}

#[test]
fn local_config_toml_still_read_without_flag() -> Result<()> {
    let scratch = Scratch::new("config-local")?;
    let cwd = scratch.path();
    let local_notes = cwd.join("local-notes");
    write_config(&cwd.join("config.toml"), &local_notes, "")?;

    succeed(inkwell(cwd, &[&repo_file(DEMO_NOTEBOOK)])?)?;

    assert_eq!(note_names(&local_notes)?.len(), 1);
    Ok(())
}

#[test]
fn missing_given_config_is_an_error() -> Result<()> {
    let scratch = Scratch::new("config-missing")?;
    let cwd = scratch.path();
    let local_notes = cwd.join("local-notes");
    write_config(&cwd.join("config.toml"), &local_notes, "")?;

    let output = inkwell(
        cwd,
        &[
            Path::new("--config"),
            &cwd.join("absent.toml"),
            &repo_file(DEMO_NOTEBOOK),
        ],
    )?;

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("absent.toml"));
    assert!(!local_notes.exists());
    assert!(!cwd.join(".config").exists(), "no user config auto-created");
    Ok(())
}

/// Convert both demo inputs into `notes`, exactly as showcase runs them.
fn run_demo(cwd: &Path, config: &Path, notes: &Path) -> Result<()> {
    for input in [DEMO_CLIPPINGS, DEMO_NOTEBOOK] {
        let output = succeed(inkwell(
            cwd,
            &[
                Path::new("--config"),
                config,
                &repo_file(input),
                Path::new("-d"),
                notes,
            ],
        )?)?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.is_empty(), "{input} warned: {stderr}");
    }
    Ok(())
}

#[test]
fn demo_runs_are_byte_identical_with_a_pinned_run_date() -> Result<()> {
    let scratch = Scratch::new("demo")?;
    let cwd = scratch.path();
    let config = cwd.join("inkwell.demo.toml");
    write_config(
        &config,
        &cwd.join("notes"),
        "pinned_run_date = \"2026-11-01T09:00\"\n",
    )?;
    let first = cwd.join("first");
    let second = cwd.join("second");

    run_demo(cwd, &config, &first)?;
    run_demo(cwd, &config, &second)?;

    let names = note_names(&first)?;
    assert_eq!(
        names,
        [
            "Harriet Vell - The Salt Road Ledger.md",
            "Imogen Hale - Tidewater Methods_ Notes on Patient Work.md",
            "Osric Pembury - A Field Guide to Quiet Machines.md",
            "Wren Adebayo - The Clockmaker's Orchard.md",
        ]
    );
    assert_eq!(note_names(&second)?, names);
    for name in &names {
        let note = fs::read(first.join(name))?;
        assert_eq!(note, fs::read(second.join(name))?, "{name} differs");
        assert!(
            String::from_utf8_lossy(&note)
                .contains("\ninkwell-last-run-date: \"2026-11-01T09:00\"\n"),
            "{name} lacks the pinned date"
        );
    }
    Ok(())
}

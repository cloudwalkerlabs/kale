//! Discover build-time companion artifacts declared by Cargo components.

use crate::{project::cargo, util::output};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

const SCHEMA: u32 = 1;

#[derive(clap::Args)]
pub(crate) struct Args {
    /// Cargo package to build.
    #[arg(short, long)]
    package: String,
    /// Cargo manifest to start from.
    #[arg(long)]
    manifest_path: Option<PathBuf>,
    /// Rust target triple for the native build.
    #[arg(long)]
    target: String,
    /// Features enabled for this Cargo build.
    #[arg(short = 'F', long)]
    features: Vec<String>,
    /// Build without the Cargo package's default features.
    #[arg(long)]
    no_default_features: bool,
    /// Enable all Cargo features.
    #[arg(long)]
    all_features: bool,
}

#[derive(Deserialize)]
struct CargoMetadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    manifest_path: PathBuf,
    metadata: serde_json::Value,
}

impl Package {
    fn component_metadata(&self) -> Option<&serde_json::Value> {
        self.metadata.pointer("/kale/component")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct Component {
    schema: u32,
    #[serde(default)]
    android_maven: Vec<String>,
    #[serde(default)]
    ios_swift_packages: Vec<SwiftPackageSpec>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct SwiftPackageSpec {
    name: Option<String>,
    product: String,
    path: Option<String>,
    url: Option<String>,
    version: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct NativeDependencies {
    pub(crate) schema: u32,
    pub(crate) android_maven: Vec<MavenDependency>,
    pub(crate) ios_swift_packages: Vec<SwiftPackageDependency>,
}

#[derive(Debug, Serialize)]
pub(crate) struct MavenDependency {
    pub(crate) coordinate: String,
    pub(crate) packages: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SwiftPackageSource {
    Path(String),
    Remote { url: String, version: String },
}

#[derive(Debug, Serialize)]
pub(crate) struct SwiftPackageDependency {
    pub(crate) name: String,
    pub(crate) product: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<String>,
    pub(crate) packages: BTreeSet<String>,
}

pub(crate) fn print(args: &Args) -> Result<()> {
    let output = discover(args)?;
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}

pub(crate) fn discover_ios_swift_packages(
    manifest_path: &Path,
    package: &str,
    target: &str,
) -> Result<Vec<SwiftPackageDependency>> {
    let args = Args {
        package: package.to_owned(),
        manifest_path: Some(manifest_path.to_owned()),
        target: target.to_owned(),
        features: Vec::new(),
        no_default_features: false,
        all_features: false,
    };
    Ok(discover(&args)?.ios_swift_packages)
}

fn discover(args: &Args) -> Result<NativeDependencies> {
    let mut tree = Command::new(cargo());
    tree.args([
        "tree",
        "--package",
        &args.package,
        "--target",
        &args.target,
        "--edges",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "--format",
        "{p}",
        "--color",
        "never",
    ]);
    args.apply_manifest_and_features(&mut tree);
    let tree = output(&mut tree)?;

    // Cargo metadata describes packages across the workspace, including features
    // enabled by other members. Use the selected app's normal dependency tree
    // for membership, and Cargo metadata for each package's declaration.
    let mut metadata = Command::new(cargo());
    metadata.args([
        "metadata",
        "--format-version",
        "1",
        "--filter-platform",
        &args.target,
    ]);
    args.apply_manifest_and_features(&mut metadata);
    let metadata: CargoMetadata =
        serde_json::from_str(&output(&mut metadata)?).context("parse Cargo metadata")?;

    resolve(&tree, &metadata)
}

impl Args {
    fn apply_manifest_and_features(&self, command: &mut Command) {
        if let Some(path) = &self.manifest_path {
            command.arg("--manifest-path").arg(path);
        }
        for features in &self.features {
            command.arg("--features").arg(features);
        }
        if self.no_default_features {
            command.arg("--no-default-features");
        }
        if self.all_features {
            command.arg("--all-features");
        }
    }
}

fn resolve(tree: &str, metadata: &CargoMetadata) -> Result<NativeDependencies> {
    // A Cargo tree row starts with the package's name and version, optionally
    // followed by a source and/or the deduplication marker. Treat collisions as
    // ambiguous when they can influence native dependency selection.
    let mut candidates: HashMap<(&str, &str), Vec<&Package>> = HashMap::new();
    for package in &metadata.packages {
        candidates
            .entry((&package.name, &package.version))
            .or_default()
            .push(package);
    }

    let mut selected = BTreeSet::new();
    let mut modules: BTreeMap<(String, String), MavenDependency> = BTreeMap::new();
    let mut swift_sources: BTreeMap<String, (SwiftPackageSource, BTreeSet<String>)> =
        BTreeMap::new();
    let mut swift_products: BTreeMap<(String, String), SwiftPackageDependency> = BTreeMap::new();
    for row in tree.lines() {
        let mut fields = row.split_whitespace();
        let name = fields.next();
        let version = fields.next().and_then(|value| value.strip_prefix('v'));
        let (Some(name), Some(version)) = (name, version) else {
            bail!("unrecognized Cargo dependency tree entry: {row}");
        };
        if !selected.insert((name, version)) {
            continue;
        }

        let candidates = candidates
            .get(&(name, version))
            .with_context(|| format!("Cargo metadata is missing dependency {name} {version}"))?;
        if !candidates
            .iter()
            .any(|package| package.component_metadata().is_some())
        {
            continue;
        }
        let [package] = candidates.as_slice() else {
            let mut ids: Vec<_> = candidates
                .iter()
                .map(|package| package.id.as_str())
                .collect();
            ids.sort_unstable();
            bail!(
                "ambiguous Cargo package {name} {version}: {}",
                ids.join(", ")
            );
        };
        let metadata = package
            .component_metadata()
            .expect("component metadata present");
        let component: Component = serde_json::from_value(metadata.clone()).with_context(|| {
            format!(
                "invalid [package.metadata.kale.component] in {}",
                package.id
            )
        })?;
        if component.schema != SCHEMA {
            bail!(
                "unsupported component schema {} in {} (expected {SCHEMA})",
                component.schema,
                package.id
            );
        }

        for coordinate in &component.android_maven {
            let (group, artifact) = maven_module(coordinate)
                .with_context(|| format!("invalid Maven coordinate in {}", package.id))?;
            let dependency = modules
                .entry((group.to_owned(), artifact.to_owned()))
                .or_insert_with(|| MavenDependency {
                    coordinate: coordinate.clone(),
                    packages: BTreeSet::new(),
                });
            if dependency.coordinate != *coordinate {
                bail!(
                    "conflicting Maven declarations: {} from {}; {} from {}",
                    dependency.coordinate,
                    dependency
                        .packages
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", "),
                    coordinate,
                    package.id
                );
            }
            dependency.packages.insert(package.id.clone());
        }

        for spec in &component.ios_swift_packages {
            let (name, product, source) = validate_swift_package(spec, &package.manifest_path)
                .with_context(|| format!("invalid iOS Swift package in {}", package.id))?;
            let (existing_source, existing_packages) = swift_sources
                .entry(name.clone())
                .or_insert_with(|| (source.clone(), BTreeSet::new()));
            if *existing_source != source {
                bail!(
                    "conflicting Swift package declarations for {name}: {} from {}; {} from {}",
                    format_swift_source(existing_source),
                    existing_packages
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", "),
                    format_swift_source(&source),
                    package.id
                );
            }
            existing_packages.insert(package.id.clone());

            let (path, url, version) = match &source {
                SwiftPackageSource::Path(path) => (Some(path.clone()), None, None),
                SwiftPackageSource::Remote { url, version } => {
                    (None, Some(url.clone()), Some(version.clone()))
                }
            };
            let entry = swift_products
                .entry((name.clone(), product.clone()))
                .or_insert_with(|| SwiftPackageDependency {
                    name,
                    product,
                    path,
                    url,
                    version,
                    packages: BTreeSet::new(),
                });
            entry.packages.insert(package.id.clone());
        }
    }

    Ok(NativeDependencies {
        schema: SCHEMA,
        android_maven: modules.into_values().collect(),
        ios_swift_packages: swift_products.into_values().collect(),
    })
}

fn validate_swift_package(
    spec: &SwiftPackageSpec,
    manifest_path: &Path,
) -> Result<(String, String, SwiftPackageSource)> {
    let product = spec.product.as_str();
    validate_swift_identifier("product", product)?;
    let name = spec.name.as_deref().unwrap_or(product);
    validate_swift_identifier("name", name)?;

    let source = match (&spec.path, &spec.url, &spec.version) {
        (Some(path), None, None) => {
            if path.is_empty() {
                bail!("Swift package path must not be empty");
            }
            let base = manifest_path.parent().unwrap_or_else(|| Path::new(""));
            let resolved = base.join(path);
            let resolved = std::fs::canonicalize(&resolved).unwrap_or(resolved);
            SwiftPackageSource::Path(resolved.to_string_lossy().into_owned())
        }
        (None, Some(url), Some(version)) => {
            if url.is_empty() || version.is_empty() {
                bail!("Swift package url and version must not be empty");
            }
            SwiftPackageSource::Remote {
                url: url.clone(),
                version: version.clone(),
            }
        }
        _ => bail!("Swift package {name:?} must specify either `path` or both `url` and `version`"),
    };
    Ok((name.to_owned(), product.to_owned(), source))
}

fn validate_swift_identifier(field: &str, value: &str) -> Result<()> {
    if !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Ok(());
    }
    bail!("expected a valid Swift package {field}, got {value:?}");
}

fn format_swift_source(source: &SwiftPackageSource) -> String {
    match source {
        SwiftPackageSource::Path(path) => format!("path={path}"),
        SwiftPackageSource::Remote { url, version } => format!("url={url} version={version}"),
    }
}

fn maven_module(coordinate: &str) -> Result<(&str, &str)> {
    let parts: Vec<_> = coordinate.split(':').collect();
    if let [group, artifact, _] = parts.as_slice()
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        })
    {
        return Ok((group, artifact));
    }
    bail!("expected a fixed group:artifact:version, got {coordinate:?}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reports_ambiguous_cargo_package_origins() {
        let metadata = serde_json::from_value(json!({
            "packages": [
                {
                    "id": "path+file:///first/widget#0.1.0", "name": "widget", "version": "0.1.0",
                    "metadata": { "kale": { "component": { "schema": 1 } } }
                },
                {
                    "id": "registry+https://example.com/index#widget@0.1.0",
                    "name": "widget", "version": "0.1.0", "metadata": null
                }
            ]
        }))
        .unwrap();
        let error = resolve("widget v0.1.0", &metadata).unwrap_err().to_string();
        assert!(
            error.contains("ambiguous Cargo package widget 0.1.0"),
            "{error}"
        );
        assert!(error.contains("file:///first/widget"), "{error}");
        assert!(error.contains("https://example.com/index"), "{error}");
    }

    #[test]
    fn reports_unsupported_component_schema() {
        let metadata = serde_json::from_value(json!({
            "packages": [{
                "id": "path+file:///widget#0.1.0", "name": "widget", "version": "0.1.0",
                "metadata": { "kale": { "component": { "schema": 2 } } }
            }]
        }))
        .unwrap();
        let error = resolve("widget v0.1.0", &metadata).unwrap_err().to_string();
        assert!(
            error.contains("unsupported component schema 2") && error.contains("file:///widget"),
            "{error}"
        );
    }
}

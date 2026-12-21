//! **The merge** of the serving extension (docs/102 §5.2).
//!
//! A deployment that `uses:` packages is checked as the document it becomes:
//! each package's `shape:` (and its `decided:` entries) with its roles bound to
//! this deployment's pools or works, merged in the order the `uses:` lists
//! them, and the deployment's own lines last. It runs before the schema sees
//! anything, as `based-on:` does in `derive.rs`, so one document reaches the
//! schema, the checks and `pact show`; every line keeps the span of the file
//! it came from, and `uses:` stays in place so the checks can read it. Every
//! package fixture is merged the same way.
//!
//! # The merge, in order
//!
//! 1. **Roles are bound.** Wherever a key, a segment of a dotted key or path,
//!    or a value of a package's `shape:` is exactly one of its roles, the names
//!    the `uses:` line binds it to take its place. A role bound to several
//!    names applies to each: a key becomes one key per name, a list item one
//!    item per name (a single value takes the first). A role may stand for a
//!    pool or for a work; which, is where its name is used.
//! 2. **Packages merge by key.** Sets of settings merge key by key. A list
//!    whose field carries `keyed-by:` in `spec/schema.yaml` merges item by item
//!    on those keys — read from the specification, never from a table here.
//!    Every other list is one value.
//! 3. **One field, one writer.** Two packages writing one key with equal
//!    values agree, which is fine. With different values the first stands
//!    and `serving/two-packages-set-one-field` names both packages and both
//!    lines: the later package is never let win in silence.
//! 4. **The deployment merges last**, and may write only the places a package
//!    leaves open — its `fill-in:` paths and its `decided:` paths — and keys no
//!    package sets. Any other key a package sets, written again by the
//!    deployment (equal or not, a value or an empty one), is
//!    `serving/a-package-field-written-outside-fill-in`, and the package's
//!    value stands: a deployment never nulls a package's key out.
//! 5. **An upgrade says what it hides.** When the catalogue also holds the
//!    version before the one used, a key the used version sets and the
//!    previous one did not, written by the deployment, is reported by
//!    `serving/a-package-field-masked-by-the-deployment` (a warning) instead of
//!    the error above, and the deployment's value stands. The decision: a
//!    deployment written against `@1` that set a key itself must not stop
//!    checking because `@2` began to set it too; the author is told what the
//!    new version added that their own line hides, and chooses.
//!
//! A `uses:` line naming no package, or a version the catalogue does not
//! hold, or leaving one of the package's roles unbound, merges nothing; [`super::packages`] says so after the schema has run,
//! so a name the schema already refused is not refused twice.
//!
//! # Paths
//!
//! A place in a deployment is written as a dotted path, the way `fill-in:` and
//! `decided:` write it: `pools.readers.models`. An item of a keyed list is
//! named by its keys, joined with `-` when there are several:
//! `route.then.read-input-write-output.carries`, `changes.resize-unit`.
//!
//! | Rule | Fires when |
//! |---|---|
//! | `serving/two-packages-set-one-field` | two packages give one key two values |
//! | `serving/a-package-field-written-outside-fill-in` | the deployment writes a key a package sets and does not leave open |
//! | `serving/a-package-field-masked-by-the-deployment` (warning) | the deployment writes a key the used version newly sets |

use std::collections::{BTreeMap, BTreeSet};

use pact_diag::{Diagnostic, Diagnostics, Span};
use pact_doc::{Entry, Map, Node, Value};
use pact_schema::{Schema, Ty};

use super::{Catalogue, Origin, Merged, text_of, words};

/// Replace every deployment that `uses:` packages, and every package fixture,
/// with its merged document.
///
/// A package line merged into several deployments is refused once, where it
/// is written ([`super::once`]).
pub fn merge_all(root: &mut Node, schema: &Schema, diags: &mut Diagnostics) {
    let mut said = Diagnostics::new();
    merge_every(root, schema, &mut said);
    super::once(&said, diags);
}

fn merge_every(root: &mut Node, schema: &Schema, diags: &mut Diagnostics) {
    let packages = root.get("packages").cloned();
    let packages = packages.as_ref();
    if let Some(deployments) = root
        .as_map_mut()
        .and_then(|m| m.get_mut("deployments"))
        .and_then(|e| e.node.as_map_mut())
    {
        for entry in deployments.values_mut() {
            entry.node = merge_one(&entry.node, packages, schema, diags);
        }
    }
    let Some(all) = root
        .as_map_mut()
        .and_then(|m| m.get_mut("packages"))
        .and_then(|e| e.node.as_map_mut())
    else {
        return;
    };
    for versions in all.values_mut() {
        let Some(versions) = versions.node.as_map_mut() else {
            continue;
        };
        for package in versions.values_mut() {
            let Some(fixtures) = package
                .node
                .as_map_mut()
                .and_then(|m| m.get_mut("fixtures"))
                .and_then(|e| e.node.as_map_mut())
            else {
                continue;
            };
            for fixture in fixtures.values_mut() {
                fixture.node = merge_one(&fixture.node, packages, schema, diags);
            }
        }
    }
}

/// Every deployment and every package fixture, as the checks read them.
///
/// The origin of each leaf is read off the merged document itself: a leaf
/// whose line is in a used package's own file was written by that package.
pub fn merged(cat: &Catalogue) -> Vec<Merged> {
    let packages = cat.root.get("packages");
    let mut out = Vec::new();
    for (name, entry) in cat.deployments().into_iter().flatten() {
        out.push(Merged {
            name: name.clone(),
            node: entry.node.clone(),
            origin: origins(&entry.node, packages),
            is_fixture: false,
        });
    }
    for (package, versions) in cat.all_packages().into_iter().flatten() {
        for (version, p) in versions.node.as_map().into_iter().flatten() {
            let fixtures = p.node.get("fixtures").and_then(Node::as_map);
            for (fixture, entry) in fixtures.into_iter().flatten() {
                out.push(Merged {
                    name: format!("{package}@{version}/{fixture}"),
                    node: entry.node.clone(),
                    origin: origins(&entry.node, packages),
                    is_fixture: true,
                });
            }
        }
    }
    out
}

/// One `uses:` line whose package and version the catalogue holds.
pub(crate) struct Use<'a> {
    /// The package's folder name.
    pub name: String,
    /// The version pinned, as its folder is named.
    pub version: String,
    /// The package document.
    pub package: &'a Node,
    /// Each role, with the names this deployment binds it to.
    pub roles: BTreeMap<String, Vec<String>>,
    /// The `uses:` line itself.
    pub line: &'a Node,
}

impl Use<'_> {
    /// `name@version`, as diagnostics name a package.
    pub fn label(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }
}

/// The roles a `uses:` line binds, each to the names it binds it to.
pub(crate) fn bindings(line: &Node) -> BTreeMap<String, Vec<String>> {
    line.get("roles")
        .and_then(Node::as_map)
        .map(|m| {
            m.iter()
                .map(|(role, e)| (role.clone(), words(Some(&e.node))))
                .collect()
        })
        .unwrap_or_default()
}

/// The `uses:` lines of a deployment whose package and version exist.
pub(crate) fn uses<'a>(deployment: &'a Node, packages: Option<&'a Node>) -> Vec<Use<'a>> {
    let Some(list) = deployment.get("uses").and_then(Node::as_list) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|line| {
            let name = line.get("package").and_then(text_of)?;
            let version = line.get("version").and_then(text_of)?;
            let package = packages?.get(&name)?.get(&version)?;
            package.as_map()?;
            Some(Use {
                name,
                version,
                package,
                roles: bindings(line),
                line,
            })
        })
        .collect()
}

/// The version of `name` published just before `version`, when the catalogue
/// holds one. Versions are compared as dotted whole numbers (`2`, `1.10`); a
/// version that is not one has no predecessor.
pub(crate) fn previous<'a>(
    packages: Option<&'a Node>,
    name: &str,
    version: &str,
) -> Option<(String, &'a Node)> {
    fn numbers(v: &str) -> Option<Vec<u64>> {
        v.trim().split('.').map(|p| p.parse().ok()).collect()
    }
    let used = numbers(version)?;
    packages?
        .get(name)?
        .as_map()?
        .iter()
        .filter_map(|(v, e)| numbers(v).map(|n| (n, v, &e.node)))
        .filter(|(n, _, _)| *n < used)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, v, node)| (v.clone(), node))
}

/// The type of the deployment group, as the catalogue's `deployments:` holds it.
pub(crate) fn deployment_ty(schema: &Schema) -> Option<&Ty> {
    let field = schema
        .group("catalog")?
        .fields
        .iter()
        .find(|f| f.name == "deployments")?;
    match &field.ty {
        Ty::MapOf(inner) => Some(inner),
        _ => None,
    }
}

/// The type of `key` inside a value of type `ty`, with the keys its list
/// merges by (empty for anything but a `keyed-by:` list).
pub(crate) fn child<'s>(
    schema: &'s Schema,
    ty: Option<&'s Ty>,
    key: &str,
) -> (Option<&'s Ty>, &'s [String]) {
    match ty {
        Some(Ty::Group(g)) => schema
            .group(g)
            .and_then(|g| g.fields.iter().find(|f| f.name == key))
            .map_or((None, &[][..]), |f| (Some(&f.ty), f.keyed_by.as_slice())),
        Some(Ty::MapOf(inner)) => (Some(inner), &[][..]),
        _ => (None, &[][..]),
    }
}

/// `deployment` with every keyed list (a field with `keyed-by:` in the
/// schema: `route.then`, `route.chooses-by`, …) put in the order of its
/// items' keys, at any depth. What a digest of a deployment is taken over:
/// `pact_doc::digest` sorts map keys but keeps list order, and reordering a
/// keyed list must move no byte of a revision (plan §3.2).
pub fn keyed_lists_in_order(schema: &Schema, deployment: &Node) -> Node {
    let mut out = deployment.clone();
    order_keyed(schema, &mut out, deployment_ty(schema), &[]);
    out
}

fn order_keyed(schema: &Schema, node: &mut Node, ty: Option<&Ty>, keyed: &[String]) {
    match &mut node.value {
        Value::Map(map) => {
            for (key, entry) in map.iter_mut() {
                let (cty, ckeyed) = child(schema, ty, key);
                order_keyed(schema, &mut entry.node, cty, ckeyed);
            }
        }
        Value::List(items) => {
            let ity = item_ty(ty);
            for item in items.iter_mut() {
                order_keyed(schema, item, ity, &[]);
            }
            if !keyed.is_empty() {
                items.sort_by_cached_key(|it| key_of(it, keyed));
            }
        }
        _ => {}
    }
}

/// The type of one item of a list of type `ty`.
pub(crate) fn item_ty(ty: Option<&Ty>) -> Option<&Ty> {
    match ty {
        Some(Ty::ListOf(inner)) => Some(inner),
        _ => None,
    }
}

/// The name of an item of a keyed list: its keys' values, joined with `-`.
pub(crate) fn key_of(item: &Node, keyed: &[String]) -> Option<String> {
    if keyed.is_empty() {
        return None;
    }
    let parts: Option<Vec<String>> = keyed
        .iter()
        .map(|k| item.get(k).and_then(text_of))
        .collect();
    parts.map(|p| p.join("-"))
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// The node at a dotted path of a deployment, reading keyed lists by their
/// keys (`route.then.read-input-write-output`) and other lists by position.
pub(crate) fn find<'a>(schema: &Schema, deployment: &'a Node, path: &str) -> Option<&'a Node> {
    let segments: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    find_in(schema, deployment, deployment_ty(schema), &[], &segments)
}

fn find_in<'a, 's>(
    schema: &'s Schema,
    node: &'a Node,
    ty: Option<&'s Ty>,
    keyed: &'s [String],
    segments: &[&str],
) -> Option<&'a Node> {
    if segments.is_empty() {
        return Some(node);
    }
    match &node.value {
        Value::Map(map) => (1..=segments.len()).find_map(|take| {
            let key = segments[..take].join(".");
            let entry = map.get(key.as_str())?;
            let (cty, ckeyed) = child(schema, ty, &key);
            find_in(schema, &entry.node, cty, ckeyed, &segments[take..])
        }),
        Value::List(items) => {
            let ity = item_ty(ty);
            if let Ok(i) = segments[0].parse::<usize>() {
                return find_in(schema, items.get(i)?, ity, &[], &segments[1..]);
            }
            (1..=segments.len()).find_map(|take| {
                let key = segments[..take].join(".");
                let found = items
                    .iter()
                    .find(|it| key_of(it, keyed).as_deref() == Some(key.as_str()))?;
                find_in(schema, found, ity, &[], &segments[take..])
            })
        }
        _ => None,
    }
}

/// Every path a document writes, maps key by key and keyed lists item by item.
fn all_paths<'s>(
    schema: &'s Schema,
    node: &Node,
    ty: Option<&'s Ty>,
    keyed: &'s [String],
    path: &str,
    out: &mut BTreeSet<String>,
) {
    if !path.is_empty() {
        out.insert(path.to_string());
    }
    match &node.value {
        Value::Map(map) => {
            for (key, entry) in map {
                let (cty, ckeyed) = child(schema, ty, key);
                all_paths(schema, &entry.node, cty, ckeyed, &join(path, key), out);
            }
        }
        Value::List(items) if !keyed.is_empty() => {
            let ity = item_ty(ty);
            for item in items {
                if let Some(k) = key_of(item, keyed) {
                    all_paths(schema, item, ity, &[], &join(path, &k), out);
                }
            }
        }
        _ => {}
    }
}

/// A dotted text with every segment that is a role replaced by the names it
/// is bound to: one text per combination.
pub(crate) fn bind_path(text: &str, roles: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut out = vec![String::new()];
    for (i, segment) in text.split('.').enumerate() {
        let names: Vec<String> = match roles.get(segment).filter(|n| !n.is_empty()) {
            Some(names) => names.clone(),
            None => vec![segment.to_string()],
        };
        out = out
            .iter()
            .flat_map(|prefix| {
                names.iter().map(move |n| {
                    if i == 0 {
                        n.clone()
                    } else {
                        format!("{prefix}.{n}")
                    }
                })
            })
            .collect();
    }
    out
}

/// A package's `shape:` with its roles bound (see the module doc, step 1).
///
/// A role is a name the author chose, so it is bound only where an author's
/// name can stand: a key of a `map of` (a pool, a work, a hand-off, a
/// `decided:` path), and a value that is not one of a closed set of words. A
/// field's own name is never a role — `home: home` binds the value and keeps
/// the key.
pub(crate) fn instantiate<'s>(
    schema: &'s Schema,
    ty: Option<&'s Ty>,
    shape: &Node,
    roles: &BTreeMap<String, Vec<String>>,
) -> Node {
    let closed = |t: Option<&Ty>| matches!(t, Some(Ty::OneOf(_)));
    let value = match &shape.value {
        Value::Map(map) => {
            let mut out = Map::new();
            let named_by_author = !matches!(ty, Some(Ty::Group(_)));
            for (key, entry) in map {
                let (cty, _) = child(schema, ty, key);
                let child = instantiate(schema, cty, &entry.node, roles);
                let keys = if named_by_author {
                    bind_path(key, roles)
                } else {
                    vec![key.clone()]
                };
                for k in keys {
                    out.insert(
                        k,
                        Entry {
                            key_span: entry.key_span.clone(),
                            node: child.clone(),
                        },
                    );
                }
            }
            Value::Map(out)
        }
        Value::List(items) => {
            let ity = item_ty(ty);
            let mut out = Vec::new();
            for item in items {
                match &item.value {
                    Value::Str(s) if !closed(ity) => out.extend(
                        bind_path(s.trim(), roles)
                            .into_iter()
                            .map(|n| Node::str(n, item.span.clone())),
                    ),
                    _ => out.push(instantiate(schema, ity, item, roles)),
                }
            }
            Value::List(out)
        }
        Value::Str(s) if !closed(ty) => {
            let bound = bind_path(s.trim(), roles);
            if bound.len() == 1 && bound[0] == s.trim() {
                Value::Str(s.clone())
            } else {
                Value::Str(bound.into_iter().next().unwrap_or_default())
            }
        }
        other => other.clone(),
    };
    Node::new(value, shape.span.clone())
}

/// What one package lays down: its `shape:` and its `decided:` entries, with
/// its roles bound.
pub(crate) fn layer(
    schema: &Schema,
    package: &Node,
    roles: &BTreeMap<String, Vec<String>>,
) -> Node {
    let ty = deployment_ty(schema);
    let mut out = match package.get("shape") {
        Some(shape) if shape.as_map().is_some() => instantiate(schema, ty, shape, roles),
        _ => Node::map(Map::new(), package.span.clone()),
    };
    if let Some(decided) = package.get("decided").filter(|d| d.as_map().is_some()) {
        let (dty, _) = child(schema, ty, "decided");
        let decided = instantiate(schema, dty, decided, roles);
        let Some(map) = out.as_map_mut() else {
            return out;
        };
        match map.get_mut("decided").and_then(|e| e.node.as_map_mut()) {
            Some(existing) => {
                for (k, e) in decided.as_map().into_iter().flatten() {
                    existing.entry(k.clone()).or_insert_with(|| e.clone());
                }
            }
            None => {
                map.insert(
                    "decided".into(),
                    Entry {
                        key_span: decided.span.clone(),
                        node: decided,
                    },
                );
            }
        }
    }
    out
}

/// The places a package leaves the deployment to write: its `fill-in:` paths
/// and the paths its `decided:` entries name, with its roles bound.
pub(crate) fn open_paths(package: &Node, roles: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut out = Vec::new();
    for fill in package.get("fill-in").and_then(Node::as_list).into_iter().flatten() {
        if let Some(path) = fill.get("path").and_then(text_of) {
            out.extend(bind_path(&path, roles));
        }
    }
    for source in [package.get("decided"), package.get("shape").and_then(|s| s.get("decided"))] {
        for key in source.and_then(Node::as_map).into_iter().flatten().map(|(k, _)| k) {
            out.extend(bind_path(key, roles));
        }
    }
    out
}

/// A short rendering of a value for a message.
pub(crate) fn shown(node: &Node) -> String {
    let text = match text_of(node) {
        Some(t) => format!("'{t}'"),
        None if matches!(node.value, Value::Null) => "nothing".to_string(),
        None => node.to_json().to_string(),
    };
    if text.chars().count() > 60 {
        format!("{}…", text.chars().take(59).collect::<String>())
    } else {
        text
    }
}

fn last_key(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// One deployment's merge in progress.
struct Merge<'s> {
    schema: &'s Schema,
    /// `name@version` of each package, in `uses:` order.
    labels: Vec<String>,
    /// The path each package's subtree was first laid down at, and by which.
    owner: BTreeMap<String, usize>,
    /// The places the deployment may write.
    open: Vec<String>,
    /// For each package whose previous version the catalogue holds: that
    /// version's label and every path it set.
    previous: Vec<Option<(String, BTreeSet<String>)>>,
}

impl<'s> Merge<'s> {
    fn owner_of(&self, path: &str) -> usize {
        let mut p = path;
        loop {
            if let Some(i) = self.owner.get(p) {
                return *i;
            }
            match p.rfind('.') {
                Some(cut) => p = &p[..cut],
                None => return 0,
            }
        }
    }

    fn is_open(&self, path: &str) -> bool {
        self.open
            .iter()
            .any(|o| path == o || path.starts_with(&format!("{o}.")))
    }

    #[allow(clippy::too_many_arguments)]
    fn package_into(
        &mut self,
        into: &mut Node,
        from: &Node,
        ty: Option<&'s Ty>,
        keyed: &'s [String],
        path: &str,
        lines: (&Span, &Span),
        layer: usize,
        diags: &mut Diagnostics,
    ) {
        match (&mut into.value, &from.value) {
            (Value::Map(a), Value::Map(b)) => {
                for (key, entry) in b {
                    let p = join(path, key);
                    let (cty, ckeyed) = child(self.schema, ty, key);
                    match a.get_mut(key) {
                        Some(existing) => self.package_into(
                            &mut existing.node,
                            &entry.node,
                            cty,
                            ckeyed,
                            &p,
                            (&entry.key_span, &existing.key_span),
                            layer,
                            diags,
                        ),
                        None => {
                            a.insert(key.clone(), entry.clone());
                            self.owner.insert(p, layer);
                        }
                    }
                }
            }
            (Value::List(a), Value::List(b)) if !keyed.is_empty() => {
                let ity = item_ty(ty);
                for item in b {
                    let found = key_of(item, keyed).and_then(|k| {
                        a.iter()
                            .position(|x| key_of(x, keyed).as_deref() == Some(k.as_str()))
                            .map(|i| (k, i))
                    });
                    match found {
                        Some((k, i)) => {
                            let there = a[i].span.clone();
                            self.package_into(
                                &mut a[i],
                                item,
                                ity,
                                &[],
                                &join(path, &k),
                                (&item.span, &there),
                                layer,
                                diags,
                            );
                        }
                        None => {
                            if let Some(k) = key_of(item, keyed) {
                                self.owner.insert(join(path, &k), layer);
                            }
                            a.push(item.clone());
                        }
                    }
                }
            }
            _ => {
                if into.to_json() == from.to_json() {
                    return;
                }
                let (here, there) = lines;
                let first = &self.labels[self.owner_of(path)];
                let later = &self.labels[layer];
                diags.push(
                    Diagnostic::error(
                        "serving/two-packages-set-one-field",
                        here.clone(),
                        format!(
                            "'{first}' and '{later}' both set '{path}': '{first}' to {} and \
                             '{later}' to {}. One field has one writer, so the later package \
                             does not win over the earlier one: the value of '{first}' is kept.",
                            shown(into),
                            shown(from)
                        ),
                        format!(
                            "Use only one of the two packages for this, or use a version of one \
                             of them that leaves `{path}` to the other — or lists it under \
                             `fill-in:` so this deployment writes it once."
                        ),
                    )
                    .with_related(there.clone(), format!("'{first}' sets '{path}' here")),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn deployment_into(
        &mut self,
        into: &mut Node,
        from: &Node,
        ty: Option<&'s Ty>,
        keyed: &'s [String],
        path: &str,
        lines: (&Span, &Span),
        diags: &mut Diagnostics,
    ) {
        match (&mut into.value, &from.value) {
            (Value::Map(a), Value::Map(b)) => {
                for (key, entry) in b {
                    let p = join(path, key);
                    let (cty, ckeyed) = child(self.schema, ty, key);
                    match a.get_mut(key) {
                        Some(existing) => self.deployment_into(
                            &mut existing.node,
                            &entry.node,
                            cty,
                            ckeyed,
                            &p,
                            (&entry.key_span, &existing.key_span),
                            diags,
                        ),
                        None => {
                            a.insert(key.clone(), entry.clone());
                        }
                    }
                }
            }
            (Value::List(a), Value::List(b)) if !keyed.is_empty() => {
                let ity = item_ty(ty);
                for item in b {
                    let found = key_of(item, keyed).and_then(|k| {
                        a.iter()
                            .position(|x| key_of(x, keyed).as_deref() == Some(k.as_str()))
                            .map(|i| (k, i))
                    });
                    match found {
                        Some((k, i)) => {
                            let there = a[i].span.clone();
                            // The keys only say which item is meant: they
                            // are its address, not a second write of it.
                            let mut rest = item.clone();
                            if let Some(m) = rest.as_map_mut() {
                                for key in keyed {
                                    m.shift_remove(key.as_str());
                                }
                            }
                            self.deployment_into(
                                &mut a[i],
                                &rest,
                                ity,
                                &[],
                                &join(path, &k),
                                (&item.span, &there),
                                diags,
                            );
                        }
                        None => a.push(item.clone()),
                    }
                }
            }
            _ => self.overwrite(into, from, path, lines, diags),
        }
    }

    /// The deployment writes `path`, which a package already set.
    fn overwrite(
        &self,
        into: &mut Node,
        from: &Node,
        path: &str,
        (here, there): (&Span, &Span),
        diags: &mut Diagnostics,
    ) {
        if self.is_open(path) {
            *into = from.clone();
            return;
        }
        let owner = self.owner_of(path);
        let label = &self.labels[owner];
        if let Some((before, set)) = &self.previous[owner]
            && !set.contains(path)
        {
            diags.push(
                Diagnostic::warning(
                    "serving/a-package-field-masked-by-the-deployment",
                    here.clone(),
                    format!(
                        "This deployment writes '{path}', which '{label}' sets and '{before}' \
                         did not. The deployment's value {} stands, and hides the {} that '{label}' \
                         added.",
                        shown(from),
                        shown(into)
                    ),
                    format!(
                        "Remove `{}` from this deployment to take what '{label}' sets, or keep \
                         it and pin `{before}` until the new version is wanted.",
                        last_key(path)
                    ),
                )
                .with_related(there.clone(), format!("'{label}' sets '{path}' here")),
            );
            *into = from.clone();
            return;
        }
        diags.push(
            Diagnostic::error(
                "serving/a-package-field-written-outside-fill-in",
                here.clone(),
                format!(
                    "This deployment writes '{path}', which '{label}' already sets (to {}) and \
                     does not leave open. A deployment writes only the places a package lists \
                     under `fill-in:` or `decided:`, and keys no package sets — even an equal \
                     value, or an empty one, is a second writer. The value of '{label}' is \
                     kept.",
                    shown(into)
                ),
                format!(
                    "Remove `{}` from this deployment, or use a version of '{label}' that lists \
                     `{path}` under `fill-in:`.",
                    last_key(path)
                ),
            )
            .with_related(there.clone(), format!("'{label}' sets '{path}' here")),
        );
    }
}

fn merge_one(
    deployment: &Node,
    packages: Option<&Node>,
    schema: &Schema,
    diags: &mut Diagnostics,
) -> Node {
    // A use that leaves a role unbound merges nothing: its lines would name
    // pools nobody wrote. [`super::packages`] says which role.
    let used: Vec<Use> = uses(deployment, packages)
        .into_iter()
        .filter(|u| {
            words(u.package.get("roles"))
                .iter()
                .all(|r| u.roles.get(r).is_some_and(|n| !n.is_empty()))
        })
        .collect();
    if used.is_empty() {
        return deployment.clone();
    }
    let ty = deployment_ty(schema);
    let mut merge = Merge {
        schema,
        labels: used.iter().map(Use::label).collect(),
        owner: BTreeMap::new(),
        open: used
            .iter()
            .flat_map(|u| open_paths(u.package, &u.roles))
            .collect(),
        previous: used
            .iter()
            .map(|u| {
                let (v, before) = previous(packages, &u.name, &u.version)?;
                let mut set = BTreeSet::new();
                all_paths(schema, &layer(schema, before, &u.roles), ty, &[], "", &mut set);
                Some((format!("{}@{v}", u.name), set))
            })
            .collect(),
    };
    let mut merged = Node::map(Map::new(), deployment.span.clone());
    for (i, u) in used.iter().enumerate() {
        let laid = layer(schema, u.package, &u.roles);
        let span = laid.span.clone();
        merge.package_into(&mut merged, &laid, ty, &[], "", (&span, &span), i, diags);
    }
    let span = deployment.span.clone();
    merge.deployment_into(&mut merged, deployment, ty, &[], "", (&span, &span), diags);
    merged.span = deployment.span.clone();
    merged
}

/// Each leaf of a merged deployment, addressed as [`super::at`] reads it, and
/// the package whose file it came from.
fn origins(deployment: &Node, packages: Option<&Node>) -> BTreeMap<String, Origin> {
    let mut files = Vec::new();
    for u in uses(deployment, packages) {
        let mut spans = BTreeSet::new();
        for part in [u.package.get("shape"), u.package.get("decided")]
            .into_iter()
            .flatten()
        {
            spans.insert(part.span.file.to_string());
        }
        for file in spans {
            files.push((file, u.name.clone(), u.version.clone()));
        }
    }
    let mut leaves_found = Vec::new();
    leaves(deployment, "", &mut leaves_found);
    let mut out = BTreeMap::new();
    for (path, file) in leaves_found {
        if let Some((_, name, version)) = files.iter().find(|(f, _, _)| *f == file) {
            out.insert(
                path,
                Origin::Package {
                    name: name.clone(),
                    version: version.clone(),
                },
            );
        }
    }
    out
}

fn leaves(node: &Node, prefix: &str, out: &mut Vec<(String, String)>) {
    match &node.value {
        Value::Map(map) if !map.is_empty() => {
            for (key, entry) in map {
                leaves(&entry.node, &join(prefix, key), out);
            }
        }
        Value::List(items) if !items.is_empty() && items.iter().all(|i| i.as_map().is_some()) => {
            for (i, item) in items.iter().enumerate() {
                leaves(item, &join(prefix, &i.to_string()), out);
            }
        }
        _ if !prefix.is_empty() => out.push((prefix.to_string(), node.span.file.to_string())),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8Path;

    fn spec() -> Schema {
        let mut d = Diagnostics::new();
        let s = pact_schema::from_doc::schema_from_yaml(
            include_str!("../../../../spec/schema.yaml"),
            &mut d,
        );
        assert!(!d.has_errors(), "{}", d.render());
        s
    }

    fn package(name: &str, text: &str) -> Node {
        pact_doc::parse_yaml(text, Utf8Path::new(name)).unwrap()
    }

    /// A catalogue of two packages and one deployment, each from its own file
    /// as the loader would read them.
    fn catalogue(deployment: &str) -> Node {
        let split = package(
            "packages/split/1/package.yaml",
            "\
description: two pools
roles: [front, back]
shape:
  pools:
    front: {can-run: [read], runs: [read]}
    back: {can-run: [write], runs: [write], settings: {batch: \"8\"}}
  hand-offs:
    kv: {from: front, to: back, every: request}
  route:
    starts-at: read
    then: [{from: read, to: write, returns: none}]
fill-in:
  - {path: pools.front.models, type: model-name}
",
        );
        let faster = package(
            "packages/faster/1/package.yaml",
            "\
description: settings
roles: [target]
shape:
  pools:
    target: {settings: {graphs: full}}
  route:
    then: [{from: read, to: write, bills: prompt}]
",
        );
        let slower = package(
            "packages/slower/1/package.yaml",
            "description: settings\nroles: [target]\nshape:\n  pools:\n    target: {settings: {batch: \"16\"}}\n",
        );
        let d = package("deployments/d/deployment.yaml", deployment);
        let mut root = Node::map(Map::new(), d.span.clone());
        let mut packages = Node::map(Map::new(), d.span.clone());
        for (name, node) in [("split", split), ("faster", faster), ("slower", slower)] {
            let mut versions = Node::map(Map::new(), node.span.clone());
            versions.insert("1", node.span.clone(), node);
            packages.insert(name, d.span.clone(), versions);
        }
        root.insert("packages", d.span.clone(), packages);
        let mut deployments = Node::map(Map::new(), d.span.clone());
        deployments.insert("d", d.span.clone(), d);
        root.insert("deployments", root.span.clone(), deployments);
        root
    }

    fn merged_deployment(deployment: &str) -> (Node, Diagnostics) {
        let mut root = catalogue(deployment);
        let mut diags = Diagnostics::new();
        merge_all(&mut root, &spec(), &mut diags);
        (root.get("deployments").unwrap().get("d").unwrap().clone(), diags)
    }

    const CLEAN: &str = "\
cluster: site
uses:
  - {package: split, version: 1, roles: {front: readers, back: writers}}
  - {package: faster, version: 1, roles: {target: [readers, writers]}}
pools:
  readers: {engine: e, models: [m]}
  writers: {engine: e}
";

    #[test]
    fn a_role_is_renamed_to_the_pool_that_plays_it() {
        let (d, diags) = merged_deployment(CLEAN);
        assert!(diags.is_empty(), "{}", diags.render());
        let pools = d.get("pools").and_then(Node::as_map).unwrap();
        assert!(pools.contains_key("readers") && pools.contains_key("writers"));
        assert!(!pools.contains_key("front") && !pools.contains_key("back"));
        let kv = d.get("hand-offs").unwrap().get("kv").unwrap();
        assert_eq!(kv.get("from").and_then(Node::as_str), Some("readers"));
        assert_eq!(kv.get("to").and_then(Node::as_str), Some("writers"));
        // `uses:` stays, so the checks can read what was merged.
        assert!(d.get("uses").is_some());
        // And the merged line keeps the span of the package file it came from.
        assert_eq!(kv.span.file.as_str(), "packages/split/1/package.yaml");
        assert_eq!(kv.span.line, 8);
    }

    #[test]
    fn a_role_bound_to_two_pools_applies_to_each() {
        let (d, _) = merged_deployment(CLEAN);
        for pool in ["readers", "writers"] {
            let graphs = find(&spec(), &d, &format!("pools.{pool}.settings.graphs"));
            assert_eq!(graphs.and_then(Node::as_str), Some("full"), "{pool}");
        }
    }

    #[test]
    fn a_keyed_list_merges_item_by_item() {
        let (d, diags) = merged_deployment(CLEAN);
        assert!(diags.is_empty(), "{}", diags.render());
        let then = d.get("route").unwrap().get("then").and_then(Node::as_list).unwrap();
        assert_eq!(then.len(), 1, "one edge, written by two packages");
        assert_eq!(then[0].get("returns").and_then(Node::as_str), Some("none"));
        assert_eq!(then[0].get("bills").and_then(Node::as_str), Some("prompt"));
        let s = spec();
        assert!(find(&s, &d, "route.then.read-write.bills").is_some());
    }

    #[test]
    fn two_packages_on_one_key_are_both_named() {
        let (_, diags) = merged_deployment(&CLEAN.replace(
            "roles: {target: [readers, writers]}}",
            "roles: {target: [readers, writers]}}\n  - {package: faster, version: 1, roles: {target: writers}}",
        ));
        assert!(diags.is_empty(), "equal values agree: {}", diags.render());

        let (d, diags) = merged_deployment(&CLEAN.replace(
            "roles: {target: [readers, writers]}}",
            "roles: {target: [readers, writers]}}\n  - {package: slower, version: 1, roles: {target: writers}}",
        ));
        let said: Vec<_> = diags.items().iter().map(|d| d.rule).collect();
        assert_eq!(said, ["serving/two-packages-set-one-field"], "{}", diags.render());
        let told = &diags.items()[0];
        assert!(told.message.contains("'split@1'") && told.message.contains("'slower@1'"));
        assert_eq!(told.span.file.as_str(), "packages/slower/1/package.yaml");
        assert_eq!(told.related[0].span.file.as_str(), "packages/split/1/package.yaml");
        assert_eq!(
            find(&spec(), &d, "pools.writers.settings.batch").and_then(Node::as_str),
            Some("8"),
            "the later package does not win"
        );
    }

    #[test]
    fn the_deployment_writes_only_what_is_left_open() {
        let (d, diags) = merged_deployment(CLEAN);
        assert!(diags.is_empty(), "{}", diags.render());
        assert_eq!(words(find(&spec(), &d, "pools.readers.models")), ["m".to_string()]);

        let (d, diags) = merged_deployment(&CLEAN.replace(
            "writers: {engine: e}",
            "writers: {engine: e, settings: {batch: \"16\"}}",
        ));
        let said: Vec<_> = diags.items().iter().map(|d| d.rule).collect();
        assert_eq!(said, ["serving/a-package-field-written-outside-fill-in"]);
        assert_eq!(
            find(&spec(), &d, "pools.writers.settings.batch").and_then(Node::as_str),
            Some("8"),
            "the package's value stands"
        );
        assert_eq!(diags.items()[0].span.file.as_str(), "deployments/d/deployment.yaml");
    }

    #[test]
    fn every_line_a_package_wrote_says_so() {
        let mut root = catalogue(CLEAN);
        merge_all(&mut root, &spec(), &mut Diagnostics::new());
        let schema = spec();
        let cat = Catalogue::new(&root, &schema);
        let all = merged(&cat);
        assert_eq!(all.len(), 1);
        let d = &all[0];
        assert_eq!(
            d.origin_of("pools.readers.runs"),
            Origin::Package {
                name: "split".into(),
                version: "1".into()
            }
        );
        assert_eq!(
            d.origin_of("pools.writers.settings.graphs"),
            Origin::Package {
                name: "faster".into(),
                version: "1".into()
            }
        );
        assert_eq!(d.origin_of("cluster"), Origin::Deployment);
        assert_eq!(d.origin_of("pools.readers.models"), Origin::Deployment);
    }

    #[test]
    fn a_path_names_each_pool_a_role_is_bound_to() {
        let roles: BTreeMap<String, Vec<String>> =
            [("t".to_string(), vec!["a".to_string(), "b".to_string()])].into();
        assert_eq!(bind_path("pools.t.settings.x", &roles), ["pools.a.settings.x", "pools.b.settings.x"]);
        assert_eq!(bind_path("route.starts-at", &roles), ["route.starts-at"]);
    }
}

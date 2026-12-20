//! A file named after a kind, inside a collection's folder, is an entry of
//! that collection.
//!
//! The loader reads `agent.yaml`, `catalog.yaml`, `tool.yaml` and the other
//! names in [`Policy::kind_stems`](crate::policy::Policy) as the file that
//! describes the folder it sits in, so `agents/desk/agent.yaml` is the agent
//! `desk` and `models/catalog.yaml` is the workspace's `models:`. The loader
//! does not know which folders are collections, so the same rule read
//! `tools/catalog.yaml` as the settings of `tools/` itself: its `description:`,
//! `connect:` and `actions:` became three tools, and the tool `catalog` the
//! author wrote did not exist. Measured on a copy of `examples/refund-desk`
//! with `tools/zendesk.yaml` renamed: three `schema/no-such-name` errors and a
//! warning that `description` is a tool nothing names.
//!
//! The specification knows which folders are collections (a workspace field
//! typed `map of group:<kind>`), so this pass, run before anything else reads
//! the document, gives such a file back its name: the settings it carried
//! become ONE entry named after the file, as any other file in that folder is.
//! `tools/catalog.yaml` is the tool `catalog`.
//!
//! A collection folder still has its own self file (FR-1.1.3), holding several
//! entries at once: `<dirname>.*` (`tools/tools.yaml`, `watch/watch.yaml`) or
//! the kind the collection holds (`tools/tool.yaml`, `agents/agent.yaml`), as
//! well as `_index.*`. Those are left alone; only a file named after some
//! OTHER kind (`tools/catalog.yaml`, `tools/agent.yaml`) is an entry.

use pact_doc::{Map, Node};
use pact_schema::Schema;

use crate::policy::Policy;

/// Give every kind-named file in a collection's folder back its name, in the
/// workspace and in what each bundle contributes.
pub fn read_as_entries(root: &mut Node, schema: &Schema) {
    let collections = crate::available::collections(schema);
    let stems = Policy::default().kind_stems;
    in_collections(root, &collections, &stems);
    let Some(bundles) = root.as_map_mut().and_then(|m| m.get_mut("bundles")) else {
        return;
    };
    for bundle in bundles
        .node
        .as_map_mut()
        .into_iter()
        .flat_map(|m| m.values_mut())
    {
        if let Some(contributes) = bundle
            .node
            .as_map_mut()
            .and_then(|m| m.get_mut("contributes"))
        {
            in_collections(&mut contributes.node, &collections, &stems);
        }
    }
}

/// The same pass over a host's catalogue (docs/101 §2), whose collections are
/// the `catalog` group's `map of group:<kind>` fields — `deployments`,
/// `engines`, `clusters` and the rest — rather than the workspace's. So
/// `engines/deployment.yaml` is the engine `deployment`, as any other file in
/// that folder is an engine.
pub fn read_as_catalogue_entries(root: &mut Node, schema: &Schema) {
    let mut collections = std::collections::BTreeMap::new();
    if let Some(catalog) = schema.group("catalog") {
        for f in &catalog.fields {
            if let pact_schema::Ty::MapOf(inner) = &f.ty
                && let pact_schema::Ty::Group(kind) = inner.as_ref()
            {
                collections.insert(f.name.clone(), kind.clone());
            }
        }
    }
    let stems = Policy::default().every_kind_stem();
    let Some(map) = root.as_map_mut() else {
        return;
    };
    for (collection, kind) in &collections {
        let Some(entry) = map.get_mut(collection) else {
            continue;
        };
        // A collection written INSIDE the catalogue's own top file — the
        // `models:` of `models/catalog.yaml` — is not a folder of files, even
        // when the catalogue's folder happens to share the collection's name.
        // Measured: without this, the shipped catalogue's twenty-one rows
        // became one row called `catalog`.
        if entry.key_span.file == entry.node.span.file {
            continue;
        }
        give_back_its_name(collection, kind, &mut entry.node, &stems);
    }
}

fn in_collections(
    holder: &mut Node,
    collections: &std::collections::BTreeMap<String, String>,
    stems: &[String],
) {
    let Some(map) = holder.as_map_mut() else {
        return;
    };
    for (collection, kind) in collections {
        if let Some(entry) = map.get_mut(collection) {
            give_back_its_name(collection, kind, &mut entry.node, stems);
        }
    }
}

/// When the collection `name` (holding entries of `kind`) was built from a
/// file named after some other kind that sits directly in the collection's own
/// folder, move that file's settings into one entry named after the file. The
/// folder's self file (`<dirname>.*`, or the kind the collection holds) is not
/// touched.
fn give_back_its_name(name: &str, kind: &str, collection: &mut Node, stems: &[String]) {
    let file = collection.span.file.clone();
    let (Some(stem), Some(folder)) = (file.file_stem(), file.parent().and_then(|p| p.file_name()))
    else {
        return;
    };
    let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if !is(folder, name) || is(stem, folder) || is(stem, kind) || !stems.iter().any(|s| is(s, stem))
    {
        return;
    }
    let stem = stem.to_string();
    let span = collection.span.clone();
    let Some(entries) = collection.as_map_mut() else {
        return;
    };
    let mine: Vec<String> = entries
        .iter()
        .filter(|(_, e)| e.key_span.file == file)
        .map(|(k, _)| k.clone())
        .collect();
    if mine.is_empty() {
        return;
    }
    let mut settings = Map::new();
    for key in mine {
        if let Some(e) = entries.shift_remove(&key) {
            settings.insert(key, e);
        }
    }
    entries.insert(
        stem,
        pact_doc::Entry {
            key_span: span.clone(),
            node: Node::map(settings, span),
        },
    );
}

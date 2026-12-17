use std::cmp::Ordering;

const SEPARATOR: char = '/';

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeNode<T> {
    Folder {
        name: String,
        path: String,
        children: Vec<TreeNode<T>>,
    },
    Leaf {
        name: String,
        path: String,
        item: T,
    },
}

impl<T> TreeNode<T> {
    pub fn name(&self) -> &str {
        match self {
            TreeNode::Folder { name, .. } | TreeNode::Leaf { name, .. } => name,
        }
    }

    pub fn leaf_count(&self) -> usize {
        match self {
            TreeNode::Folder { children, .. } => children.iter().map(TreeNode::leaf_count).sum(),
            TreeNode::Leaf { .. } => 1,
        }
    }
}

pub fn build_tree<T>(items: impl IntoIterator<Item = (String, T)>) -> Vec<TreeNode<T>> {
    let mut roots = Vec::new();
    for (path, item) in items {
        insert(&mut roots, "", &path, path.as_str(), item);
    }
    sort(&mut roots);
    roots
}

fn insert<T>(nodes: &mut Vec<TreeNode<T>>, parent: &str, full: &str, rest: &str, item: T) {
    let rest = rest.trim_start_matches(SEPARATOR);
    match rest.split_once(SEPARATOR) {
        Some((folder, remainder)) if !folder.is_empty() && !remainder.is_empty() => {
            let path = join(parent, folder);
            let index = match nodes.iter().position(
                |node| matches!(node, TreeNode::Folder { path: existing, .. } if *existing == path),
            ) {
                Some(index) => index,
                None => {
                    nodes.push(TreeNode::Folder {
                        name: folder.to_owned(),
                        path: path.clone(),
                        children: Vec::new(),
                    });
                    nodes.len() - 1
                }
            };
            if let TreeNode::Folder { children, .. } = &mut nodes[index] {
                insert(children, &path, full, remainder, item);
            }
        }
        _ => nodes.push(TreeNode::Leaf {
            name: rest.trim_end_matches(SEPARATOR).to_owned(),
            path: full.to_owned(),
            item,
        }),
    }
}

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}{SEPARATOR}{name}")
    }
}

fn sort<T>(nodes: &mut [TreeNode<T>]) {
    nodes.sort_by(compare);
    for node in nodes {
        if let TreeNode::Folder { children, .. } = node {
            sort(children);
        }
    }
}

fn compare<T>(left: &TreeNode<T>, right: &TreeNode<T>) -> Ordering {
    let rank = |node: &TreeNode<T>| matches!(node, TreeNode::Leaf { .. });
    rank(left)
        .cmp(&rank(right))
        .then_with(|| left.name().to_lowercase().cmp(&right.name().to_lowercase()))
        .then_with(|| left.name().cmp(right.name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(names: &[&str]) -> Vec<TreeNode<()>> {
        build_tree(names.iter().map(|name| (name.to_string(), ())))
    }

    fn outline(nodes: &[TreeNode<()>], depth: usize, lines: &mut Vec<String>) {
        for node in nodes {
            match node {
                TreeNode::Folder { name, children, .. } => {
                    lines.push(format!("{}{name}/", "  ".repeat(depth)));
                    outline(children, depth + 1, lines);
                }
                TreeNode::Leaf { name, .. } => lines.push(format!("{}{name}", "  ".repeat(depth))),
            }
        }
    }

    fn lines(names: &[&str]) -> Vec<String> {
        let mut lines = Vec::new();
        outline(&tree(names), 0, &mut lines);
        lines
    }

    #[test]
    fn flat_names_stay_flat_and_sorted() {
        assert_eq!(
            lines(&["main", "develop", "Beta"]),
            ["Beta", "develop", "main"]
        );
    }

    #[test]
    fn names_are_split_on_slashes_with_folders_first() {
        assert_eq!(
            lines(&[
                "main",
                "feat/02-git-read",
                "feat/ui/sidebar",
                "hotfix/login",
                "feat/01-scaffold",
            ]),
            [
                "feat/",
                "  ui/",
                "    sidebar",
                "  01-scaffold",
                "  02-git-read",
                "hotfix/",
                "  login",
                "main",
            ]
        );
    }

    #[test]
    fn a_branch_can_share_its_name_with_a_folder() {
        assert_eq!(lines(&["feat", "feat/x"]), ["feat/", "  x", "feat"]);
    }

    #[test]
    fn leaves_keep_their_full_path_and_folders_their_prefix() {
        let nodes = tree(&["a/b/c"]);
        let TreeNode::Folder { path, children, .. } = &nodes[0] else {
            panic!("expected a folder");
        };
        assert_eq!(path, "a");
        let TreeNode::Folder { path, children, .. } = &children[0] else {
            panic!("expected a folder");
        };
        assert_eq!(path, "a/b");
        let TreeNode::Leaf { path, .. } = &children[0] else {
            panic!("expected a leaf");
        };
        assert_eq!(path, "a/b/c");
        assert_eq!(children[0].name(), "c");
    }

    #[test]
    fn empty_segments_do_not_create_folders() {
        assert_eq!(lines(&["/odd", "trailing/"]), ["odd", "trailing"]);
    }

    #[test]
    fn leaf_counts_include_nested_folders() {
        let nodes = tree(&["a/b/c", "a/d", "e"]);
        assert_eq!(nodes[0].leaf_count(), 2);
        assert_eq!(nodes[1].leaf_count(), 1);
    }
}

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::doc_path::DocPath;
use crate::git::BranchKey;
use crate::name::VarName;

pub type LabelledNames = BTreeMap<DocPath, BTreeSet<VarName>>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct BranchLabels {
    branch: BranchKey,
    documents: LabelledNames,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LabelsOfBranches(Vec<BranchLabels>);

impl LabelsOfBranches {
    pub const MAX_BRANCHES: usize = 100;
    pub const MAX_NAMES: usize = 5_000;

    pub fn of(&self, branch: &BranchKey) -> Option<&LabelledNames> {
        let found = self.0.iter().find(|labels| labels.branch == *branch);
        found.map(|labels| &labels.documents)
    }

    pub fn branches(&self) -> impl Iterator<Item = &BranchKey> {
        self.0.iter().map(|labels| &labels.branch)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&BranchKey, &DocPath, &VarName)> {
        self.0.iter().flat_map(|labels| {
            let documents = labels.documents.iter();
            documents.flat_map(move |(document, names)| {
                names
                    .iter()
                    .map(move |name| (&labels.branch, document, name))
            })
        })
    }

    pub fn put(&mut self, branch: BranchKey, mut documents: LabelledNames) {
        documents.retain(|_, names| !names.is_empty());
        self.0.retain(|labels| labels.branch != branch);
        if documents.is_empty() {
            return;
        }
        self.0.push(BranchLabels { branch, documents });
        while self.0.len() > Self::MAX_BRANCHES
            || (self.0.len() > 1 && self.iter().count() > Self::MAX_NAMES)
        {
            self.0.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(number: usize) -> BranchKey {
        format!("branch:b{number}").parse().unwrap()
    }

    fn names(count: usize) -> LabelledNames {
        let names = (0..count).map(|number| VarName::parse(&format!("n{number}")).unwrap());
        let dev = "environments/dev.yaml".parse().unwrap();
        LabelledNames::from([(dev, names.collect())])
    }

    fn kept(labels: &LabelsOfBranches) -> Vec<&BranchKey> {
        labels.branches().collect()
    }

    #[test]
    fn the_branch_that_was_put_longest_ago_goes_first() {
        let mut labels = LabelsOfBranches::default();
        for number in 0..LabelsOfBranches::MAX_BRANCHES {
            labels.put(branch(number), names(1));
        }
        labels.put(branch(0), names(1));
        assert_eq!(kept(&labels).len(), LabelsOfBranches::MAX_BRANCHES);
        labels.put(branch(1_000), names(1));
        assert_eq!(kept(&labels).len(), LabelsOfBranches::MAX_BRANCHES);
        assert_eq!(labels.of(&branch(1)), None);
        assert_eq!(labels.of(&branch(0)), Some(&names(1)));
    }

    #[test]
    fn the_names_are_limited_but_the_last_branch_stays_whole() {
        let mut labels = LabelsOfBranches::default();
        labels.put(branch(1), names(1));
        labels.put(branch(2), names(LabelsOfBranches::MAX_NAMES - 1));
        assert_eq!(kept(&labels), [&branch(1), &branch(2)]);
        labels.put(branch(3), names(1));
        assert_eq!(kept(&labels), [&branch(2), &branch(3)]);
        let many = names(LabelsOfBranches::MAX_NAMES + 1);
        labels.put(branch(4), many.clone());
        assert_eq!(kept(&labels), [&branch(4)]);
        assert_eq!(labels.of(&branch(4)), Some(&many));
    }

    #[test]
    fn a_branch_without_labels_takes_no_place() {
        let mut labels = LabelsOfBranches::default();
        labels.put(branch(1), names(2));
        labels.put(branch(1), names(0));
        assert_eq!(labels, LabelsOfBranches::default());
    }
}

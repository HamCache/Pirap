use crate::git::{CommitId, CommitInfo};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lanes(Vec<Option<CommitId>>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub lane: usize,
    pub has_line_above: bool,
    pub passing: Vec<usize>,
    pub to_parents: Vec<usize>,
}

impl GraphRow {
    pub fn width(&self) -> usize {
        self.passing
            .iter()
            .chain(&self.to_parents)
            .chain([&self.lane])
            .max()
            .map_or(1, |last| last + 1)
    }
}

impl Lanes {
    pub fn place(&mut self, page: &[CommitInfo]) -> Vec<GraphRow> {
        page.iter().map(|commit| self.place_one(commit)).collect()
    }

    fn place_one(&mut self, commit: &CommitInfo) -> GraphRow {
        let waiting = self.lane_waiting_for(&commit.id);
        let lane = waiting.unwrap_or_else(|| self.free_lane());
        self.0[lane] = None;
        let passing = self
            .0
            .iter()
            .enumerate()
            .filter_map(|(index, wanted)| wanted.as_ref().map(|_| index))
            .collect();
        let mut to_parents = Vec::with_capacity(commit.parents.len());
        for parent in &commit.parents {
            let target = self.lane_waiting_for(parent).unwrap_or_else(|| {
                let target = if self.0[lane].is_none() {
                    lane
                } else {
                    self.free_lane()
                };
                self.0[target] = Some(parent.clone());
                target
            });
            if !to_parents.contains(&target) {
                to_parents.push(target);
            }
        }
        while self.0.last().is_some_and(Option::is_none) {
            self.0.pop();
        }
        GraphRow {
            lane,
            has_line_above: waiting.is_some(),
            passing,
            to_parents,
        }
    }

    fn lane_waiting_for(&self, id: &CommitId) -> Option<usize> {
        self.0.iter().position(|wanted| wanted.as_ref() == Some(id))
    }

    fn free_lane(&mut self) -> usize {
        self.0.iter().position(Option::is_none).unwrap_or_else(|| {
            self.0.push(None);
            self.0.len() - 1
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Timestamp;

    fn id(number: usize) -> CommitId {
        CommitId::parse(&format!("{number:040x}")).unwrap()
    }

    fn history(commits: &[(usize, &[usize])]) -> Vec<CommitInfo> {
        commits
            .iter()
            .map(|(number, parents)| CommitInfo {
                id: id(*number),
                parents: parents.iter().copied().map(id).collect(),
                author: String::new(),
                committed_at: Timestamp::default(),
                summary: String::new(),
                refs: Vec::new(),
            })
            .collect()
    }

    fn assert_lines_reach_every_parent(commits: &[CommitInfo], rows: &[GraphRow]) {
        for (index, commit) in commits.iter().enumerate() {
            let expected: Vec<&CommitId> = commit.parents.iter().collect();
            let mut reached = Vec::new();
            for start in &rows[index].to_parents {
                let end = (index + 1..rows.len())
                    .find(|below| !rows[*below].passing.contains(start))
                    .expect("a line ends at a commit of this test");
                assert_eq!(rows[end].lane, *start);
                assert!(rows[end].has_line_above);
                reached.push(&commits[end].id);
            }
            reached.sort();
            let mut expected = expected;
            expected.sort();
            expected.dedup();
            assert_eq!(reached, expected, "parents of row {index}");
        }
    }

    #[test]
    fn a_straight_history_is_one_lane() {
        let commits = history(&[(3, &[2]), (2, &[1]), (1, &[])]);
        let rows = Lanes::default().place(&commits);
        assert!(rows.iter().all(|row| row.lane == 0 && row.width() == 1));
        assert!(!rows[0].has_line_above);
        assert!(rows[2].to_parents.is_empty());
    }

    #[test]
    fn a_merge_opens_a_lane_and_the_base_closes_it() {
        let commits = history(&[(4, &[2, 3]), (3, &[1]), (2, &[1]), (1, &[])]);
        let rows = Lanes::default().place(&commits);
        let row = |lane, has_line_above, passing: &[usize], to_parents: &[usize]| GraphRow {
            lane,
            has_line_above,
            passing: passing.to_vec(),
            to_parents: to_parents.to_vec(),
        };
        assert_eq!(
            rows,
            [
                row(0, false, &[], &[0, 1]),
                row(1, true, &[0], &[1]),
                row(0, true, &[1], &[1]),
                row(1, true, &[], &[]),
            ]
        );
        assert_lines_reach_every_parent(&commits, &rows);
    }

    #[test]
    fn a_second_root_starts_its_own_lane_and_frees_it() {
        let commits = history(&[(5, &[4]), (9, &[]), (8, &[]), (4, &[])]);
        let rows = Lanes::default().place(&commits);
        assert_eq!(
            rows.iter().map(|row| row.lane).collect::<Vec<_>>(),
            [0, 1, 1, 0]
        );
    }

    #[test]
    fn a_branch_stays_in_its_lane_when_the_one_beside_it_ends() {
        let commits = history(&[(5, &[4]), (9, &[8]), (4, &[]), (8, &[7]), (7, &[])]);
        let rows = Lanes::default().place(&commits);
        assert_eq!(
            rows.iter().map(|row| row.lane).collect::<Vec<_>>(),
            [0, 1, 0, 1, 1]
        );
        assert_lines_reach_every_parent(&commits, &rows);
    }

    #[test]
    fn generated_histories_connect_and_pages_continue() {
        for seed in 1..60_u64 {
            let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut roll = |limit: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                usize::try_from(state % 1009).unwrap() % limit
            };
            let total = 60;
            let shape: Vec<(usize, Vec<usize>)> = (0..total)
                .rev()
                .map(|number| {
                    let wanted = if number == 0 { 0 } else { roll(4) };
                    let parents = (0..wanted)
                        .map(|_| number - 1 - roll(number.min(8)))
                        .collect();
                    (number, parents)
                })
                .collect();
            let borrowed: Vec<(usize, &[usize])> = shape
                .iter()
                .map(|(number, parents)| (*number, parents.as_slice()))
                .collect();
            let commits = history(&borrowed);
            let whole = Lanes::default().place(&commits);
            assert_lines_reach_every_parent(&commits, &whole);

            let mut lanes = Lanes::default();
            let paged: Vec<GraphRow> = commits
                .chunks(7)
                .flat_map(|page| lanes.place(page))
                .collect();
            assert_eq!(paged, whole);
        }
    }
}

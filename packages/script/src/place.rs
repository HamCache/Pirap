pub(crate) const SCRIPT: &str = "script";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) line: u32,
    pub(crate) column: u32,
}

impl Place {
    pub(crate) fn in_stack(stack: &str) -> Option<Self> {
        stack.lines().find_map(|frame| {
            let place = frame
                .rsplit_once('(')
                .map_or(frame.trim().trim_start_matches("at "), |(_, place)| {
                    place.trim_end_matches(')')
                });
            let mut numbers = place.strip_prefix(SCRIPT)?.strip_prefix(':')?.split(':');
            let line = numbers.next()?.parse().ok()?;
            let column = numbers.next()?.parse().ok()?;
            Some(Self { line, column })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_frame_of_the_script_is_its_place() {
        let stack = "    at fail (pirap:chai:3:9)\n    at check (script:12:5)\n    at <anonymous> (script:2:1)\n";
        let found = Place::in_stack(stack);
        assert_eq!(
            found,
            Some(Place {
                line: 12,
                column: 5
            })
        );
        assert_eq!(
            Place::in_stack("    at script:7:3"),
            Some(Place { line: 7, column: 3 })
        );
        for other in [
            "",
            "    at f (native)",
            "    at f (my-script:1:1)",
            "at (script:x:1)",
        ] {
            assert_eq!(Place::in_stack(other), None, "{other}");
        }
    }
}

#!/usr/bin/env bash
# Takes the pictures of the README again: main.png, find-usages.png and find-action.png.
#
#   docs/images/screenshots.sh <verstack> [<folder for the pictures>]
#
# <verstack> is a debug build with the driver of GPUI Kit:
#
#   scripts/heavy cargo build --bin verstack --features gpui-kit/driver
#
# Copy target/debug/verstack to a scratch folder first and give that copy: another build can replace the original
# while the script runs. The pictures go into the folder of this script if you give no folder.
#
# The script makes a small Rust project and a separate HOME in a temporary folder. The project is trusted in that HOME,
# so rust-analyzer starts and no question opens. The window has 1200 × 800 points and never comes to the front. The
# points of the clicks fit the layout of 2026-12-28. If the tree or the editor changes its sizes, look at the first
# picture and correct the points.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
  echo "usage: docs/images/screenshots.sh <verstack> [<folder for the pictures>]" >&2
  exit 64
fi

repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
bin="$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
out="$(cd "${2:-$(dirname "$0")}" && pwd -P)"
# The real path: Verstack keeps trusted projects by their real paths, and /var is a link on macOS.
tmp="$(cd "$(mktemp -d)" && pwd -P)"
trap 'rm -rf "$tmp"' EXIT

project="$tmp/station"
mkdir -p "$project/src" "$tmp/home/Library/Application Support/Verstack"
echo "$project" >"$tmp/home/Library/Application Support/Verstack/trusted-projects.txt"
# The toolchain of this repository has rust-analyzer.
cp "$repo/rust-toolchain.toml" "$project/"
printf '/target\n' >"$project/.gitignore"

cat >"$project/Cargo.toml" <<'EOF'
[package]
name = "station"
version = "0.1.0"
edition = "2024"
EOF

cat >"$project/README.md" <<'EOF'
# station

Reads the temperatures of weather stations and prints a summary.
EOF

cat >"$project/src/main.rs" <<'EOF'
mod reading;
mod stats;

use reading::Reading;
use stats::Summary;

const SAMPLE: &str = "\
airport, -3.5
airport, -1.0
harbor, 4.2
harbor, 6.8
hill, -9.1
";

fn main() {
    let readings: Vec<Reading> = SAMPLE
        .lines()
        .filter_map(|line| line.parse().ok())
        .collect();

    match Summary::of(&readings) {
        Some(summary) => println!("{summary}"),
        None => println!("No readings."),
    }
}
EOF

cat >"$project/src/reading.rs" <<'EOF'
use std::fmt;
use std::str::FromStr;

/// One temperature reading of a weather station.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub station: String,
    pub celsius: f64,
}

#[derive(Debug, PartialEq)]
pub enum ParseError {
    MissingComma,
    BadNumber(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::MissingComma => write!(f, "expected `station, celsius`"),
            ParseError::BadNumber(text) => write!(f, "not a number: {text}"),
        }
    }
}

impl FromStr for Reading {
    type Err = ParseError;

    fn from_str(line: &str) -> Result<Self, Self::Err> {
        let (station, value) = line.split_once(',').ok_or(ParseError::MissingComma)?;
        let celsius = value
            .trim()
            .parse()
            .map_err(|_| ParseError::BadNumber(value.trim().to_string()))?;
        Ok(Reading {
            station: station.trim().to_string(),
            celsius,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_line() {
        let reading: Reading = "hill, 12.5".parse().unwrap();
        assert_eq!(reading.station, "hill");
        assert_eq!(reading.celsius, 12.5);
    }

    #[test]
    fn rejects_a_line_without_a_comma() {
        assert_eq!("hill".parse::<Reading>(), Err(ParseError::MissingComma));
    }
}
EOF

# The mistake on line 31 is on purpose: the field is a u32, and `readings.len()` is a usize.
cat >"$project/src/stats.rs" <<'EOF'
use std::fmt;

use crate::reading::Reading;

/// The lowest, the highest and the mean temperature of a set of readings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub count: u32,
}

impl Summary {
    /// Returns `None` if there are no readings.
    pub fn of(readings: &[Reading]) -> Option<Summary> {
        let first = readings.first()?;
        let mut min = first.celsius;
        let mut max = first.celsius;
        let mut total = 0.0;
        for reading in readings {
            min = min.min(reading.celsius);
            max = max.max(reading.celsius);
            total += reading.celsius;
        }
        let count = readings.len();
        Some(Summary {
            min,
            max,
            mean: total / count as f64,
            count,
        })
    }

    /// The difference between the highest and the lowest temperature.
    pub fn spread(&self) -> f64 {
        self.max - self.min
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} readings: min {:.1} °C, max {:.1} °C, mean {:.1} °C",
            self.count, self.min, self.max, self.mean
        )
    }
}
EOF

# rust-analyzer needs the real rustup and cargo folders, not those of the temporary HOME.
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
# With TERM set and a start in the project, Verstack uses this environment and starts no login shell.
export TERM="${TERM:-xterm-256color}" GPUI_KIT_DRIVER=stdin GPUI_KIT_DRIVER_SIZE=1200x800

# Runs Verstack with the steps on standard input. The driver does the steps in order, and Verstack quits after the
# last one. A step `wait` waits inside the driver.
run() {
  local name="$1"
  (cd "$project" && HOME="$tmp/home" "$bin" "$project" >"$tmp/$name.log" 2>&1)
  if [[ ! -f "$out/$name.png" ]]; then
    tail -n 20 "$tmp/$name.log" >&2
    echo "no picture $out/$name.png" >&2
    exit 1
  fi
  echo "$out/$name.png"
}

# Points of the window: the arrow of src (34, 68), the rows of main.rs (105, 92) and stats.rs (105, 140) after src
# expands, the word `count` on line 31 of stats.rs (430, 641), and the word `Summary` on line 7 (420, 162). The waits
# give rust-analyzer time to index the standard library and to run cargo check.

rm -f "$out/main.png" "$out/find-usages.png" "$out/find-action.png"

# An error with Error Description ⌘F1, and the usages of the name at the caret.
run main <<EOF
wait 1500
click 34 68
wait 300
click 105 140 count=2
wait 25000
click 430 641
wait 1500
key cmd-f1
wait 1500
screenshot $out/main.png
EOF

# Find Usages ⌥F7 and the Find tool window.
run find-usages <<EOF
wait 1500
click 34 68
wait 300
click 105 92 count=2
wait 300
click 105 140 count=2
wait 25000
click 420 162
wait 500
key alt-f7
wait 4000
screenshot $out/find-usages.png
EOF

# Find Action ⇧⌘A with the focus in the editor, so that the rows show the keys of the editor. Find Action does not need
# rust-analyzer, so a short wait is enough.
run find-action <<EOF
wait 1500
click 34 68
wait 300
click 105 140 count=2
wait 4000
click 430 641
wait 500
key cmd-shift-a
wait 500
type l
wait 60
type i
wait 60
type n
wait 60
type e
wait 800
screenshot $out/find-action.png
EOF

use clap::{Parser, Subcommand};
use itertools::Itertools;
use std::error::Error;
use std::fmt;
use std::fmt::Formatter;
use std::io::{BufRead, BufReader, Result};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Minimum atom size to use / keep.
    #[arg(long, default_value_t = 3)]
    minsize: usize,
    /// Regexes to load into the engine, subcommands will apply to this set.
    regexes: PathBuf,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Lists the matching regexes for each input.
    ///
    /// Matching regexes are printed as a single space-separated line of
    /// indices.
    Matching { inputs: Option<PathBuf> },
    /// Prints the atom-formula for each regex in the input, as a single line.
    ///
    /// Regexes which do not have a formula (either no recognizable atom, or
    /// the atoms were optimized out of the automaton) are shown as the
    /// placeholder `<<UNFILTERED>>`.
    Formulas,
    /// For each input, prints all atoms recognized in it. Atoms are
    /// double-quoted and separated by a space.
    Atoms { inputs: Option<PathBuf> },
    /// Evals each input against the graph, for each formula which contains at
    /// least one matched atom show the current resolution of that formula.
    ///
    /// Activated entries use brackets for grouping instead of parens or quotes.
    ///
    /// Because this generates more than one line of output per input, an empty
    /// line separates the outputs for each input. Two empty lines in a row means
    /// the input didn't match any non-unfiltered regex.
    Eval { inputs: Option<PathBuf> },
}

fn main() -> std::result::Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    let regexes = BufReader::new(std::fs::File::open(cli.regexes)?)
        .lines()
        .collect::<Result<Vec<String>>>()?;

    let builder = regex_filtered::Builder::new_atom_len(cli.minsize).push_all(&regexes)?;

    match cli.command {
        Commands::Matching { inputs } => {
            let f = builder.build()?;
            for item in input_iter(inputs)? {
                let input = item?;
                println!("{}", f.matching(&input).map(|(idx, _)| idx).join(" "));
            }
        }
        Commands::Atoms { inputs } => {
            let f = builder.explore()?;
            let atoms = f.atoms();
            for item in input_iter(inputs)? {
                println!(
                    "{}",
                    f.matching_atoms(&item?)
                        .map(|n| Debugger(&atoms[n]))
                        .join(" ")
                );
            }
        }
        Commands::Formulas => {
            let f = builder.explore()?;
            let sc = Default::default();
            for (i, _) in regexes.iter().enumerate() {
                match f.regex_formula(i, &sc) {
                    None => unreachable!("input indexes are regexes used to construct the graph"),
                    Some(None) => println!("<<UNFILTERED>>"),
                    Some(Some(f)) => println!("{f:?}"),
                }
            }
        }
        Commands::Eval { inputs } => {
            let f = builder.explore()?;
            let mut sc = Default::default();
            for item in input_iter(inputs)? {
                let item = item?;
                let atoms = f.matching_atoms(&item);
                let (atoms, atoms2) = atoms.tee();
                f.prefilter(&mut sc, atoms2);
                for regex in f.atom_to_all(atoms) {
                    match f.regex_formula(regex, &sc) {
                        None => unreachable!("input indexes are graph regexes"),
                        Some(None) => unreachable!("input indexes were matched from an atom"),
                        Some(Some(f)) => println!("{f:?}"),
                    }
                }
                println!()
            }
        }
    }

    Ok(())
}

/// Shunts a [`Display`] implementation to [`Debug`], allows either printing
/// [`Debug`] types in [`Display`] contexts or forcing the use of a [`Debug`]
/// form in a [`Display`] context.
struct Debugger<T>(T);
impl<T: fmt::Debug> fmt::Display for Debugger<T> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

fn input_iter(input: Option<PathBuf>) -> Result<Box<dyn Iterator<Item = Result<String>>>> {
    Ok(if let Some(p) = input {
        Box::new(BufReader::new(std::fs::File::open(p)?).lines())
    } else {
        Box::new(std::io::stdin().lines())
    })
}

//! Prints the licenses of the syntaxes that come from bat, for `scripts/licenses.py`.

fn main() {
    let rule = "-".repeat(80);
    for license in two_face::acknowledgement::listing().for_syntaxes() {
        println!("{rule}\nSyntax highlighting: {}\n{rule}\n\n{}\n", license.rel_path.display(), license.text.trim_end());
    }
}

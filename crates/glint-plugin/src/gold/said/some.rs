// What `test::words` is tried on: it is read as a text, and never compiled.
fn says() {
    say!("Save");
    say!("{n} files in \"{name}\"", n = 2, name = folder);
    sentence!(
        "One line \
         that goes on"
    );
}

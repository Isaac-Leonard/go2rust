pub fn ExampleMapFS() {
    let mut fsys = fstest::MapFS! {
        "hello.txt" : map! { Data : & [byte] ("hello") }, "docs/readme.txt" : map! { Data
        : & [byte] ("documentation") }, "readme.link" : map! { Data : & [byte]
        ("docs/readme.txt"), Mode : fs.ModeSymlink },
    };
}

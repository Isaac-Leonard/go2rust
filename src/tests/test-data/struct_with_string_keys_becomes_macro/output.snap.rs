pub fn ExampleMapFS() {
    let mut fsys = fstest::MapFS! {
        "hello.txt" : hash_map! { Data : & [byte] ("hello") }, "docs/readme.txt" :
        hash_map! { Data : & [byte] ("documentation") }, "readme.link" : hash_map! { Data
        : & [byte] ("docs/readme.txt"), Mode : fs.ModeSymlink },
    };
}

package fstest_test
func ExampleMapFS() {
	fsys := fstest.MapFS{
		"hello.txt": {
			Data: []byte("hello"),
		},
		"docs/readme.txt": {
			Data: []byte("documentation"),
		},
		"readme.link": {
			Data: []byte("docs/readme.txt"),
			Mode: fs.ModeSymlink,
		},
	}
}

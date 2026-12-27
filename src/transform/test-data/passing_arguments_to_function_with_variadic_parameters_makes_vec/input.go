package test

func test() {
	variadic("hello", 42, 89, 1000)
}

func variadic(first string, variadic ...int) {}

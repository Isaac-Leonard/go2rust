package test

func test() {
	switch tc := tc.(type) {
	case interface {
		SetRGBA64(x, y int, c color.RGBA64)
	}:
	}
}

package main;
type inner struct{inner_key string}
type outter struct{outter_key inner}
func test () {test:=outter{outter_key :{inner_key :"hello"}}}
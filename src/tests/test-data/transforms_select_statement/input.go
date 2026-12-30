package test
func test(){
select {
case res1 := <-chan1:
dothing()
case res2 := <-chan2:
do_other_thing()
}}
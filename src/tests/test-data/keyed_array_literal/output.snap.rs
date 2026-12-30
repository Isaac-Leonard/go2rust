pub fn TestResolverDialFunc(t: &mut testing::T) {
    w.AddIP({
        let array: [byte; 16] = [Default::default(); 16];
        array[1 as usize] = 1;
        array[15 as usize] = 15;
        array
    })
}

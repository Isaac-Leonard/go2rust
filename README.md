# Go2Rust
A tool to help convert Golang code to rust.
## What it can do
- transforms almost all go expressions, statements and types to rust equivalents.
- Infers types for most constants and static variables and inserts the correct type in the generated code.
- Entire packages can be converted at once rather then having to convert each file individually.
- Replaces variables with names of rust keywords with `r#name` where name is the variable name.
## What it cannot do
It cannot always correctly transform type instantiations or index expressions and may get them confused due to the overlap in syntax.
Issue [76971](https://github.com/golang/go/issues/76971) on the golang Go repository indicates that these cannot be distinguished during the parsing phase.
## Road map
- Provide an equivalent to the Go standard library.
- Allow specifying custom hooks through dynamic library loading.
- Resolve package imports for type inference.
- Read the go.mod file and related files to figure out dependencies.
- Fetch dependencies and analyse them for type inference of the transformed code.
- Replace common go standard library function calls with rust equivalents through hooks.
- Allow for distinguishing between hooks that run before type inference and after.
## AI Usage
For my fork of the Gosyn crate that this project relies on, AI was used by the project author to review a pull request I made and I did use the LLM generated feedback along with the AI generated test cases to fix issues with my original changes.

I also suspect AI has been further used in writing the code for gosyn before my fork however I have read the majority of the code and have made major modifications so it can be used in this project.

I have not used any AI of my own for writing or reviewing code in this project and do not plan to in the future.

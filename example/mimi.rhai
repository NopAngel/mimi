let cc = "gcc";
let cflags = "-Wall -O2";
rule(["%.o"], ["%.c"], [cc + " " + cflags + " -c $< -o $@"]);
rule(["app"], ["main.o", "util.o"], [cc + " " + cflags + " -o $@ $^"]);
phony("clean", ["rm -f app *.o"]);

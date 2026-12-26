#include <stdio.h>
#include "util.h"    // ← nuevo
int main(void) {
    printf("2 + 3 = %d\n", util_add(2, 3));
    return 0;
}

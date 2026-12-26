CC ?= gcc
CFLAGS := -Wall -O2

main.o: CFLAGS += -g

VPATH = src

ifeq ($(MODE),debug)
  CFLAGS += -g
else
  CFLAGS += -O3
endif

SRC := $(wildcard src/*.c)
OBJ := $(patsubst src/%.c,%.o,$(SRC))

app: $(OBJ)
	$(CC) $(CFLAGS) -o $@ $^

%.o: %.c
	$(CC) $(CFLAGS) -c $< -o $@

.PHONY: clean
clean:
	-rm -f app *.o

CFLAGS += -MMD -MP
-include $(OBJ:.o=.d)

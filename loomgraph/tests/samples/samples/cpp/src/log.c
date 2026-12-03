#include "log.h"
#include <stdio.h>

static int counter;

void log_line(const char *s) {
  printf("%s", s);
  bump();
}

static void bump(void) { counter++; }

typedef struct {
  int level;
} LogConfig;

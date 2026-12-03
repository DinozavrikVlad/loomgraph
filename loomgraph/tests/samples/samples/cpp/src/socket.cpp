#include "net/socket.h"
#include <vector>

namespace net {
void Socket::open() {
  connect(PORT);
  this->reset();
}

void Socket::reset() {}

int connect(int port) { return port; }
}

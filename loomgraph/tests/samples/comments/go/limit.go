package limit

// Key is the counter's key: the client's address.
func Key() string { return "" }

const (
	// Burst is how many requests pass at once.
	Burst = 3
)

// Window is how long the counter remembers.
const Window = 60

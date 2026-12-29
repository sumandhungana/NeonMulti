
// Goroutines, and the parts of `runtime` and `time` that they need.

// Starts a goroutine, which runs goroutineMain.
func startGoroutine(call func())

// The function that the current goroutine was started with.
func goroutineFunction() func()

// Lets others continue if this one has run for long enough. Loops call it.
func pauseGoroutine()

// Lets others continue.
func runtimeGosched()

// Lets others continue for some nanoseconds, or forever.
func sleepFor(nanoseconds int64)
func waitForever()

func goroutineMain() { goroutineFunction()() }
func goStatement(call func()) {
	if call == nil {
		failWith("fatal error: go of nil func value\n")
	}
	startGoroutine(call)
}

type time_Duration int64

func timeSleep(d time_Duration) {
	if d > 0 {
		sleepFor(int64(d))
	}
}

func (d time_Duration) Nanoseconds() int64  { return int64(d) }
func (d time_Duration) Microseconds() int64 { return int64(d) / 1000 }
func (d time_Duration) Milliseconds() int64 { return int64(d) / 1000000 }
func (d time_Duration) Seconds() float64    { return timeIn(d, 1000000000) }
func (d time_Duration) Minutes() float64    { return timeIn(d, 60000000000) }
func (d time_Duration) Hours() float64      { return timeIn(d, 3600000000000) }

// Dividing the whole part on its own keeps more digits.
func timeIn(d, unit time_Duration) float64 {
	return float64(d/unit) + float64(d%unit)/float64(unit)
}
func (d time_Duration) Abs() time_Duration {
	if d == -9223372036854775808 {
		return 9223372036854775807
	}
	if d < 0 {
		return -d
	}
	return d
}
func (d time_Duration) Truncate(unit time_Duration) time_Duration {
	if unit <= 0 {
		return d
	}
	return d - d%unit
}
func (d time_Duration) Round(unit time_Duration) time_Duration {
	if unit <= 0 {
		return d
	}
	rest := d % unit
	if d < 0 {
		if uint64(-rest)*2 < uint64(unit) {
			return d - rest
		}
		if lower := d - rest - unit; lower < d {
			return lower
		}
		return -9223372036854775808
	}
	if uint64(rest)*2 < uint64(unit) {
		return d - rest
	}
	if higher := d - rest + unit; higher > d {
		return higher
	}
	return 9223372036854775807
}
func (d time_Duration) String() string {
	if d == 0 {
		return "0s"
	}
	text := ""
	rest := uint64(d)
	if d < 0 {
		text = "-"
		rest = -rest
	}
	switch {
	case rest < 1000:
		return text + formatUint(rest) + "ns"
	case rest < 1000000:
		return text + timeDecimal(rest, 1000) + "µs"
	case rest < 1000000000:
		return text + timeDecimal(rest, 1000000) + "ms"
	}
	minutes := rest / 60000000000
	if minutes >= 60 {
		text += formatUint(minutes/60) + "h"
	}
	if minutes > 0 {
		text += formatUint(minutes%60) + "m"
	}
	return text + timeDecimal(rest%60000000000, 1000000000) + "s"
}

// Divides by a power of ten, without zeros at the end.
func timeDecimal(value, unit uint64) string {
	text := formatUint(value / unit)
	if value%unit == 0 {
		return text
	}
	digits := formatUint(unit + value%unit)
	end := len(digits)
	for digits[end-1] == '0' {
		end--
	}
	return text + "." + digits[1:end]
}

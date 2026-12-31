//! The functions that the NeonMulti runtime provides to compiled code.
//!
//! `neon-runtime` implements them with the C calling convention. Compiler crates
//! use these descriptions to declare and check calls.

use crate::AbiType::{self, F32, F64, I32, I64, Ptr, Ref};

/// The interface of a runtime function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeFunction {
    /// The symbol name.
    pub symbol: &'static str,
    /// The parameter types.
    pub parameters: &'static [AbiType],
    /// The result type, or `None` if the function returns nothing.
    pub result: Option<AbiType>,
    /// Whether the function can collect garbage. It keeps its arguments alive only if the
    /// caller does.
    pub may_collect: bool,
}

const fn procedure(symbol: &'static str, parameters: &'static [AbiType]) -> RuntimeFunction {
    RuntimeFunction {
        symbol,
        parameters,
        result: None,
        may_collect: false,
    }
}

/// Writes any buffered output. Every program calls this before it ends.
pub const FLUSH: RuntimeFunction = procedure("neon_flush", &[]);

/// Writes a message (address, length) and a line break to standard error, then
/// ends the process with exit code 1. Does not return.
pub const FAIL: RuntimeFunction = procedure("neon_fail", &[Ptr, I64]);

/// Prints text (address, length). It should be UTF-8, but is written as it is.
pub const PRINT_TEXT: RuntimeFunction = procedure("neon_print_text", &[Ptr, I64]);

/// Prints the platform's line separator.
pub const PRINT_LINE: RuntimeFunction = procedure("neon_print_line", &[]);

/// Prints a signed integer in decimal.
pub const PRINT_I64: RuntimeFunction = procedure("neon_print_i64", &[I64]);

/// Prints an unsigned integer in decimal.
pub const PRINT_U64: RuntimeFunction = procedure("neon_print_u64", &[I64]);

/// Prints bytes of an array (array, offset, length), which must be within it. The array can be
/// null if there are none.
pub const PRINT_BYTES: RuntimeFunction = procedure("neon_print_bytes", &[Ref, I64, I64]);

/// Copies elements between arrays of the same type, which can be the same array (target,
/// offset, source, offset, number of elements, size of an element in bytes). All of them must
/// be within the arrays, which can be null if there are none.
pub const COPY_ELEMENTS: RuntimeFunction =
    procedure("neon_copy_elements", &[Ref, I64, Ref, I64, I64, I64]);

/// Compares bytes of two arrays (array, offset, length of each), which must be within them.
/// Returns -1, 0 or 1 if the first ones are less, equal or greater.
pub const COMPARE_BYTES: RuntimeFunction =
    java("neon_compare_bytes", &[Ref, I64, I64, Ref, I64, I64], I32);

/// Prints `true` or `false`; any value but 0 is true.
pub const PRINT_BOOL: RuntimeFunction = procedure("neon_print_bool", &[I32]);

/// Prints the character for one UTF-16 code unit, or `?` for a lone surrogate.
pub const PRINT_UTF16: RuntimeFunction = procedure("neon_print_utf16", &[I32]);

/// Prints a `float` the way Java's `Float.toString` formats it.
pub const JAVA_PRINT_F32: RuntimeFunction = procedure("neon_java_print_f32", &[F32]);

/// Prints a `double` the way Java's `Double.toString` formats it.
pub const JAVA_PRINT_F64: RuntimeFunction = procedure("neon_java_print_f64", &[F64]);

/// Prints a `float32` the way Go's `fmt.Println` formats it.
pub const GO_PRINT_F32: RuntimeFunction = procedure("neon_go_print_f32", &[F32]);

/// Prints a `float64` the way Go's `fmt.Println` formats it.
pub const GO_PRINT_F64: RuntimeFunction = procedure("neon_go_print_f64", &[F64]);

/// Ends the program like a Go panic that nothing recovers from, with exit code 2, given its
/// message (address, length). Does not return.
pub const GO_PANIC: RuntimeFunction = procedure("neon_go_panic", &[Ptr, I64]);

/// Returns a number for an object (or 0 for null) that stays the same and that no other has, like
/// an address in Go.
pub const GO_ADDRESS: RuntimeFunction = java("neon_go_address", &[Ref], I64);

/// Writes bytes of an array (the array, a start and a length) to standard error and ends the program
/// like a panic. Does not return.
pub const GO_FAIL: RuntimeFunction = procedure("neon_go_fail", &[Ref, I64, I64]);

/// Writes a number like Go's `strconv.FormatFloat` to an array of bytes that is long enough, and
/// returns the length (number, verb, precision or -1, size in bits, array).
pub const GO_FORMAT_FLOAT: RuntimeFunction =
    java("neon_go_format_float", &[F64, I32, I64, I64, Ref], I64);

/// Returns a hash of bytes of an array (the array, a start and a length).
pub const GO_HASH_BYTES: RuntimeFunction = java("neon_go_hash_bytes", &[Ref, I64, I64], I64);

/// Returns a hash of a floating-point number, which is the same for equal ones.
pub const GO_HASH_FLOAT: RuntimeFunction = java("neon_go_hash_float", &[F64], I64);

/// Returns another number each time.
pub const GO_RANDOM: RuntimeFunction = java("neon_go_random", &[], I64);

/// Starts a goroutine, which calls [`THREAD_ENTRY`], given the object for the function that it runs.
/// Ends the program if there is not enough memory.
pub const GO_START: RuntimeFunction = procedure("neon_go_start", &[Ref]);

/// Returns the object that the current goroutine was started with, or null for the first one.
pub const GO_FUNCTION: RuntimeFunction = RuntimeFunction {
    symbol: "neon_go_function",
    parameters: &[],
    result: Some(Ref),
    may_collect: false,
};

/// Lets other goroutines continue if the current one has run for long enough.
pub const GO_PAUSE: RuntimeFunction = waiting("neon_go_pause", &[], None);

/// Lets other goroutines continue.
pub const GO_YIELD: RuntimeFunction = waiting("neon_go_yield", &[], None);

/// Lets other goroutines continue for some nanoseconds.
pub const GO_SLEEP: RuntimeFunction = waiting("neon_go_sleep", &[I64], None);

/// Returns the number of the current goroutine, for [`GO_WAKE`].
pub const GO_CURRENT: RuntimeFunction = java("neon_go_current", &[], I64);

/// Lets a goroutine continue that called [`GO_WAIT`], or does soon, given its number.
pub const GO_WAKE: RuntimeFunction = procedure("neon_go_wake", &[I64]);

/// Lets other goroutines continue until [`GO_WAKE`] is called for the current one. Ends the program
/// with exit code 2 once none can.
pub const GO_WAIT: RuntimeFunction = waiting("neon_go_wait", &[], None);

/// Whether Go shows a character as it is in quotes, as 0 or 1.
pub const GO_IS_PRINTABLE: RuntimeFunction = java("neon_go_is_printable", &[I32], I32);

/// Ends the program like [`GO_PANIC`] because of a wrong index (what is wrong, as in the
/// constants below; the index; the number that it exceeds; 1 if the index is unsigned or else
/// 0). Does not return.
pub const GO_BOUNDS: RuntimeFunction = procedure("neon_go_bounds", &[I32, I64, I64, I32]);

/// For [`GO_BOUNDS`]: `[x]`, compared to the length.
pub const GO_INDEX: i32 = 0;
/// For [`GO_BOUNDS`]: `[:x]`, compared to the length.
pub const GO_HIGH_LENGTH: i32 = 1;
/// For [`GO_BOUNDS`]: `[:x]`, compared to the capacity.
pub const GO_HIGH_CAPACITY: i32 = 2;
/// For [`GO_BOUNDS`]: `[x:y]`.
pub const GO_LOW: i32 = 3;
/// For [`GO_BOUNDS`]: `[::x]`, compared to the length.
pub const GO_LIMIT_LENGTH: i32 = 4;
/// For [`GO_BOUNDS`]: `[::x]`, compared to the capacity.
pub const GO_LIMIT_CAPACITY: i32 = 5;
/// For [`GO_BOUNDS`]: `[:x:y]`.
pub const GO_HIGH: i32 = 6;
/// For [`GO_BOUNDS`]: `[x:y:]`.
pub const GO_LOW_OF_THREE: i32 = 7;

/// Returns the capacity that Go gives a slice when it has to grow (old capacity, new length,
/// size of an element in Go in bytes, 1 if elements contain pointers in Go or else 0).
pub const GO_GROW: RuntimeFunction = java("neon_go_grow", &[I64, I64, I64, I32], I64);

/// Ends the program like [`GO_PANIC`] unless Go can create a slice (length, capacity, size of
/// an element in Go in bytes).
pub const GO_CHECK_MAKE: RuntimeFunction = procedure("neon_go_check_make", &[I64, I64, I64]);

/// Decodes the UTF-8 character of an array of bytes at an offset (array, offset, offset where
/// the bytes end, which must be greater). Returns the character, and its length in the upper
/// half. Invalid bytes are the character U+FFFD of length 1.
pub const GO_DECODE: RuntimeFunction = java("neon_go_decode", &[Ref, I64, I64], I64);

const fn math(symbol: &'static str, parameters: &'static [AbiType]) -> RuntimeFunction {
    RuntimeFunction {
        symbol,
        parameters,
        result: Some(F64),
        may_collect: false,
    }
}

/// Computes the square root.
pub const MATH_SQRT: RuntimeFunction = math("neon_math_sqrt", &[F64]);

/// Computes the largest integer that is not greater.
pub const MATH_FLOOR: RuntimeFunction = math("neon_math_floor", &[F64]);

/// Computes the smallest integer that is not less.
pub const MATH_CEIL: RuntimeFunction = math("neon_math_ceil", &[F64]);

/// Computes the nearest integer, ties to even.
pub const MATH_RINT: RuntimeFunction = math("neon_math_rint", &[F64]);

/// Computes the sine.
pub const MATH_SIN: RuntimeFunction = math("neon_math_sin", &[F64]);

/// Computes the cosine.
pub const MATH_COS: RuntimeFunction = math("neon_math_cos", &[F64]);

/// Computes the tangent.
pub const MATH_TAN: RuntimeFunction = math("neon_math_tan", &[F64]);

/// Computes the arc sine.
pub const MATH_ASIN: RuntimeFunction = math("neon_math_asin", &[F64]);

/// Computes the arc cosine.
pub const MATH_ACOS: RuntimeFunction = math("neon_math_acos", &[F64]);

/// Computes the arc tangent.
pub const MATH_ATAN: RuntimeFunction = math("neon_math_atan", &[F64]);

/// Computes e raised to a number.
pub const MATH_EXP: RuntimeFunction = math("neon_math_exp", &[F64]);

/// Computes the natural logarithm.
pub const MATH_LOG: RuntimeFunction = math("neon_math_log", &[F64]);

/// Computes the logarithm to base 10.
pub const MATH_LOG10: RuntimeFunction = math("neon_math_log10", &[F64]);

/// Computes the cube root.
pub const MATH_CBRT: RuntimeFunction = math("neon_math_cbrt", &[F64]);

/// Computes the angle of a point given as y and x.
pub const MATH_ATAN2: RuntimeFunction = math("neon_math_atan2", &[F64, F64]);

/// Raises a number to a power, with Java's rules for NaN and infinity.
pub const JAVA_POW: RuntimeFunction = math("neon_java_pow", &[F64, F64]);

const fn java(
    symbol: &'static str,
    parameters: &'static [AbiType],
    result: AbiType,
) -> RuntimeFunction {
    RuntimeFunction {
        symbol,
        parameters,
        result: Some(result),
        // The function may create the object that it returns.
        may_collect: matches!(result, Ref),
    }
}

/// Prints a Java string, or `null`.
pub const JAVA_PRINT_STRING: RuntimeFunction = procedure("neon_java_print_string", &[Ref]);

/// Ends the program like an uncaught exception, described by a string. Does not
/// return.
pub const JAVA_FAIL: RuntimeFunction = procedure("neon_java_fail", &[Ref]);

/// Writes a string to standard error, after all output so far.
pub const JAVA_PRINT_ERROR: RuntimeFunction = procedure("neon_java_print_error", &[Ref]);

/// Returns the platform's line separator as a string.
pub const JAVA_LINE_SEPARATOR: RuntimeFunction = java("neon_java_line_separator", &[], Ref);

/// Tells the runtime the type indices of strings and of arrays of characters, for the
/// objects that it creates. Has to be called before any other function for Java that
/// returns a reference.
pub const JAVA_START: RuntimeFunction = procedure("neon_java_start", &[I32, I32]);

/// Returns a number that stays the same for an object and tends to differ between
/// objects.
pub const JAVA_IDENTITY: RuntimeFunction = java("neon_java_identity", &[Ref], I32);

/// Returns the program's arguments as an array of strings, given its type index.
pub const JAVA_ARGUMENTS: RuntimeFunction = java("neon_java_arguments", &[I32], Ref);

/// Joins two strings, neither of which is null, into a new one.
pub const JAVA_JOIN: RuntimeFunction = java("neon_java_join", &[Ref, Ref], Ref);

/// Creates an array of references that are null (array, length), with the type of a given
/// array of references. The length must not be negative.
pub const JAVA_NEW_LIKE: RuntimeFunction = java("neon_java_new_like", &[Ref, I32], Ref);

/// Returns 1 if there is memory for an array (length, element size in bytes), or else 0. The
/// memory is kept until the next object is created. The numbers must not be negative.
pub const JAVA_HAS_ROOM: RuntimeFunction = RuntimeFunction {
    symbol: "neon_java_has_room",
    parameters: &[I32, I32],
    result: Some(I32),
    may_collect: true,
};

/// Copies part of a string (offset, length), which must be within it.
pub const JAVA_SLICE: RuntimeFunction = java("neon_java_slice", &[Ref, I32, I32], Ref);

/// Copies an array of characters into a new string.
pub const JAVA_FROM_CHARS: RuntimeFunction = java("neon_java_from_chars", &[Ref], Ref);

/// Copies part of an array of characters (offset, length), which must be within it,
/// into a new string.
pub const JAVA_FROM_PART: RuntimeFunction = java("neon_java_from_part", &[Ref, I32, I32], Ref);

/// Copies a string into a new array of characters.
pub const JAVA_TO_CHARS: RuntimeFunction = java("neon_java_to_chars", &[Ref], Ref);

/// Converts an integer to a string.
pub const JAVA_TEXT_I64: RuntimeFunction = java("neon_java_text_i64", &[I64], Ref);

/// Converts a `float` to a string.
pub const JAVA_TEXT_F32: RuntimeFunction = java("neon_java_text_f32", &[F32], Ref);

/// Converts a `double` to a string.
pub const JAVA_TEXT_F64: RuntimeFunction = java("neon_java_text_f64", &[F64], Ref);

/// Returns 1 if a string is a valid decimal number for `JAVA_PARSE_F64`, or else 0.
pub const JAVA_IS_NUMBER: RuntimeFunction = java("neon_java_is_number", &[Ref], I32);

/// Converts a string to the nearest `double`.
pub const JAVA_PARSE_F64: RuntimeFunction = java("neon_java_parse_f64", &[Ref], F64);

/// Converts a string to the nearest `float`.
pub const JAVA_PARSE_F32: RuntimeFunction = java("neon_java_parse_f32", &[Ref], F32);

/// Returns the bits of a `float`, with the same ones for every NaN.
pub const JAVA_BITS_F32: RuntimeFunction = java("neon_java_bits_f32", &[F32], I32);

/// Returns the bits of a `double`, with the same ones for every NaN.
pub const JAVA_BITS_F64: RuntimeFunction = java("neon_java_bits_f64", &[F64], I64);

/// Converts a string to upper case.
pub const JAVA_UPPER: RuntimeFunction = java("neon_java_upper", &[Ref], Ref);

/// Converts a string to lower case.
pub const JAVA_LOWER: RuntimeFunction = java("neon_java_lower", &[Ref], Ref);

/// Reads a line from standard input with the characters that end it, as a string. Returns null
/// at the end of the input. Shows all output so far first.
pub const JAVA_READ_LINE: RuntimeFunction = java("neon_java_read_line", &[], Ref);

/// Returns the milliseconds since the beginning of 1970.
pub const JAVA_MILLIS: RuntimeFunction = java("neon_java_millis", &[], I64);

/// Returns the nanoseconds since some time that stays the same while the program runs.
pub const JAVA_NANOS: RuntimeFunction = java("neon_java_nanos", &[], I64);

/// Returns 64 random bits that nobody can predict, from the operating system.
pub const JAVA_RANDOM: RuntimeFunction = java("neon_java_random", &[], I64);

/// Ends the program with an exit code, after writing any buffered output. Does not return.
pub const JAVA_EXIT: RuntimeFunction = procedure("neon_java_exit", &[I32]);

/// Returns 1 if a Unicode character is a letter, plus 2 for upper case or 4 for lower case.
pub const JAVA_LETTER: RuntimeFunction = java("neon_java_letter", &[I32], I32);

/// Returns the number of processors.
pub const JAVA_PROCESSORS: RuntimeFunction = java("neon_java_processors", &[], I32);

/// Returns a number of bytes on the managed heap: all for 0, those that are in use for 1, or the
/// most that it can have for 2.
pub const JAVA_MEMORY: RuntimeFunction = java("neon_java_memory", &[I32], I64);

/// The name of the function that threads call. It takes and returns nothing. Compiled code passes
/// its address to [`START`] if it has one.
pub const THREAD_ENTRY: &str = "<thread>";

/// Returns whether another thread wants to have its turn (not 0). Then the current one should
/// call [`THREAD_PAUSE`] soon.
pub const PAUSE_REQUESTED: RuntimeFunction = java("neon_pause_requested", &[], I32);

const fn waiting(
    symbol: &'static str,
    parameters: &'static [AbiType],
    result: Option<AbiType>,
) -> RuntimeFunction {
    RuntimeFunction {
        symbol,
        parameters,
        result,
        // Other threads run in the meantime.
        may_collect: true,
    }
}

/// Lets other threads have their turn.
pub const THREAD_PAUSE: RuntimeFunction = waiting("neon_thread_pause", &[], None);

/// Starts a thread (the object that represents it, 1 if the program does not wait for it or
/// else 0), which calls [`THREAD_ENTRY`]. Returns its number, or 0 if there cannot be more. The
/// number of the first thread is 1.
pub const THREAD_START: RuntimeFunction = java("neon_thread_start", &[Ref, I32], I32);

/// Returns the object that represents the current thread, or null for the first one.
pub const THREAD_CURRENT: RuntimeFunction = RuntimeFunction {
    symbol: "neon_thread_current",
    parameters: &[],
    result: Some(Ref),
    may_collect: false,
};

/// Waits for some nanoseconds. Returns 1 if the thread was interrupted, or else 0.
pub const THREAD_SLEEP: RuntimeFunction = waiting("neon_thread_sleep", &[I64], Some(I32));

/// Waits for the end of a thread (its number, the limit in nanoseconds or -1). Returns like
/// [`THREAD_SLEEP`].
pub const THREAD_JOIN: RuntimeFunction = waiting("neon_thread_join", &[I32, I64], Some(I32));

/// Interrupts a thread, given its number.
pub const THREAD_INTERRUPT: RuntimeFunction = procedure("neon_thread_interrupt", &[I32]);

/// Returns 1 if a thread was interrupted, or else 0 (its number, 1 to forget it or else 0).
pub const THREAD_INTERRUPTED: RuntimeFunction = java("neon_thread_interrupted", &[I32, I32], I32);

/// Returns what a thread does, given its number: 0 if it ended, 1 if it runs or could, 2 if it
/// waits, 3 if it waits with a limit, or 4 if it waits for a lock.
pub const THREAD_STATE: RuntimeFunction = java("neon_thread_state", &[I32], I32);

/// Waits at the end of the first thread until all others end that the program waits for.
pub const THREAD_FINISH: RuntimeFunction = waiting("neon_thread_finish", &[], None);

/// Waits until no other thread holds the lock of an object, and takes it. A thread can do this
/// several times.
pub const MONITOR_ENTER: RuntimeFunction = waiting("neon_monitor_enter", &[Ref], None);

/// Gives up the lock of an object, if done as often as [`MONITOR_ENTER`]. Returns 0 if the
/// current thread does not hold it, or else 1.
pub const MONITOR_EXIT: RuntimeFunction = java("neon_monitor_exit", &[Ref], I32);

/// Gives up the lock of an object and waits for a message about it (the limit in nanoseconds or
/// -1), then takes the lock again. Returns 1 if the thread was interrupted, 2 if it does not
/// hold the lock, or else 0.
pub const MONITOR_WAIT: RuntimeFunction = waiting("neon_monitor_wait", &[Ref, I64], Some(I32));

/// Sends a message about an object to one thread that waits for it, or to all if the number is
/// not 0. Returns like [`MONITOR_EXIT`].
pub const MONITOR_NOTIFY: RuntimeFunction = java("neon_monitor_notify", &[Ref, I32], I32);

/// Returns 1 if the current thread holds the lock of an object, or else 0.
pub const MONITOR_HELD: RuntimeFunction = java("neon_monitor_held", &[Ref], I32);

/// Notes that the current thread initializes a class, given a number for it.
pub const CLASS_BEGIN: RuntimeFunction = procedure("neon_class_begin", &[I32]);

/// Notes that the initialization of a class has ended (its number, 1 if it failed or else 0).
pub const CLASS_END: RuntimeFunction = procedure("neon_class_end", &[I32, I32]);

/// Waits while another thread initializes a class. Returns 1 if that failed, or else 0.
pub const CLASS_WAIT: RuntimeFunction = waiting("neon_class_wait", &[I32], Some(I32));

/// Prepares the garbage collector: types and their number, addresses of the global variables
/// that hold references and their number, and the address of [`THREAD_ENTRY`] or null. Compiled code with heap types calls this first. Like
/// the functions below, only code generators call it, so it is not part of [`ALL`].
pub const START: RuntimeFunction = procedure("neon_start", &[Ptr, I64, Ptr, I64, Ptr]);

/// Ends the program because the stack of references is full. Does not return.
pub const OVERFLOW: RuntimeFunction = procedure("neon_overflow", &[]);

/// Creates a managed object (size in bytes including the header, header) with fields
/// that are zero.
pub const ALLOCATE_OBJECT: RuntimeFunction = java("neon_allocate_object", &[I64, I64], Ref);

/// Creates a managed array (length, element size in bytes, header) filled with zeros. The
/// length must not be negative.
pub const ALLOCATE_ARRAY: RuntimeFunction = java("neon_allocate_array", &[I64, I64, I64], Ref);

/// Every runtime function that NIR can call.
pub const ALL: &[RuntimeFunction] = &[
    FLUSH,
    FAIL,
    PRINT_TEXT,
    PRINT_LINE,
    PRINT_I64,
    PRINT_U64,
    PRINT_BYTES,
    COPY_ELEMENTS,
    COMPARE_BYTES,
    PRINT_BOOL,
    PRINT_UTF16,
    JAVA_PRINT_F32,
    JAVA_PRINT_F64,
    GO_PRINT_F32,
    GO_PRINT_F64,
    GO_PANIC,
    GO_ADDRESS,
    GO_FAIL,
    GO_FORMAT_FLOAT,
    GO_HASH_BYTES,
    GO_HASH_FLOAT,
    GO_RANDOM,
    GO_START,
    GO_FUNCTION,
    GO_PAUSE,
    GO_YIELD,
    GO_SLEEP,
    GO_CURRENT,
    GO_WAKE,
    GO_WAIT,
    GO_IS_PRINTABLE,
    GO_BOUNDS,
    GO_GROW,
    GO_CHECK_MAKE,
    GO_DECODE,
    MATH_SQRT,
    MATH_FLOOR,
    MATH_CEIL,
    MATH_RINT,
    MATH_SIN,
    MATH_COS,
    MATH_TAN,
    MATH_ASIN,
    MATH_ACOS,
    MATH_ATAN,
    MATH_EXP,
    MATH_LOG,
    MATH_LOG10,
    MATH_CBRT,
    MATH_ATAN2,
    JAVA_POW,
    JAVA_PRINT_STRING,
    JAVA_FAIL,
    JAVA_PRINT_ERROR,
    JAVA_LINE_SEPARATOR,
    JAVA_START,
    JAVA_IDENTITY,
    JAVA_ARGUMENTS,
    JAVA_JOIN,
    JAVA_NEW_LIKE,
    JAVA_HAS_ROOM,
    JAVA_SLICE,
    JAVA_FROM_CHARS,
    JAVA_FROM_PART,
    JAVA_TO_CHARS,
    JAVA_TEXT_I64,
    JAVA_TEXT_F32,
    JAVA_TEXT_F64,
    JAVA_IS_NUMBER,
    JAVA_PARSE_F64,
    JAVA_PARSE_F32,
    JAVA_BITS_F32,
    JAVA_BITS_F64,
    JAVA_UPPER,
    JAVA_LOWER,
    JAVA_READ_LINE,
    JAVA_MILLIS,
    JAVA_NANOS,
    JAVA_RANDOM,
    JAVA_EXIT,
    JAVA_LETTER,
    JAVA_PROCESSORS,
    JAVA_MEMORY,
    PAUSE_REQUESTED,
    THREAD_PAUSE,
    THREAD_START,
    THREAD_CURRENT,
    THREAD_SLEEP,
    THREAD_JOIN,
    THREAD_INTERRUPT,
    THREAD_INTERRUPTED,
    THREAD_STATE,
    THREAD_FINISH,
    MONITOR_ENTER,
    MONITOR_EXIT,
    MONITOR_WAIT,
    MONITOR_NOTIFY,
    MONITOR_HELD,
    CLASS_BEGIN,
    CLASS_END,
    CLASS_WAIT,
];

/// Finds a runtime function by symbol name.
#[must_use]
pub fn find(symbol: &str) -> Option<&'static RuntimeFunction> {
    ALL.iter().find(|function| function.symbol == symbol)
}

// Stand-in for the private sample-file tests (tests/SampleFiles.private.cs), which use files that aren't published.
#if !PRIVATE_SAMPLES
static class SampleFiles { public static int Run() { return 0; } }
#endif

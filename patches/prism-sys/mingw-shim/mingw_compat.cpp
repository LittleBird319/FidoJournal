// Pieces prism expects from Microsoft's toolchain that MinGW's libraries leave out.
#include <windows.h>
#include <cerrno>
#include <cstdlib>
#include <cstring>

struct IJawsApi;

// MinGW finds an interface's ID through this function; JAWS's header only gives it to MSVC.
template <> const GUID &__mingw_uuidof<IJawsApi>() {
  static const GUID id = {0x123DEDB4, 0x2CF6, 0x429C, {0xA2, 0xAB, 0xCC, 0x80, 0x9E, 0x55, 0x16, 0xCE}};
  return id;
}

extern "C" {
// SAPI's wave format ID, missing from MinGW's sapi library.
extern const GUID SPDFID_WaveFormatEx;
const GUID SPDFID_WaveFormatEx = {0xC31ADBAE, 0x527F, 0x4ff5, {0xA2, 0x30, 0xF6, 0x2B, 0xB6, 0x1F, 0xF7, 0x0C}};

// _dupenv_s, which the older C runtime MinGW uses doesn't have.
static errno_t __cdecl prism_dupenv_s(char **buffer, size_t *length, const char *name) {
  if (buffer == nullptr || name == nullptr)
    return EINVAL;
  *buffer = nullptr;
  if (length != nullptr)
    *length = 0;
  const char *value = std::getenv(name);
  if (value == nullptr)
    return 0;
  const size_t size = std::strlen(value) + 1;
  char *copy = static_cast<char *>(std::malloc(size));
  if (copy == nullptr)
    return ENOMEM;
  std::memcpy(copy, value, size);
  *buffer = copy;
  if (length != nullptr)
    *length = size;
  return 0;
}
errno_t(__cdecl *__imp__dupenv_s)(char **, size_t *, const char *) = prism_dupenv_s;
}

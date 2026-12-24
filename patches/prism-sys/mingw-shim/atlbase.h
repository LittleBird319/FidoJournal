// The small part of Microsoft's ATL that prism uses (CComPtr and CComHeapPtr), for building prism
// with MinGW, which has no ATL.
#pragma once
#include <objbase.h>
#include <unknwn.h>
#include <memory>
#include <utility>

template <class T> class CComPtr {
public:
  T *p = nullptr;
  CComPtr() noexcept = default;
  CComPtr(T *lp) noexcept : p(lp) {
    if (p) p->AddRef();
  }
  CComPtr(const CComPtr &other) noexcept : p(other.p) {
    if (p) p->AddRef();
  }
  CComPtr(CComPtr &&other) noexcept : p(other.p) { other.p = nullptr; }
  ~CComPtr() { Release(); }
  CComPtr &operator=(T *lp) noexcept {
    if (lp) lp->AddRef();
    Release();
    p = lp;
    return *this;
  }
  CComPtr &operator=(const CComPtr &other) noexcept { return *this = other.p; }
  CComPtr &operator=(CComPtr &&other) noexcept {
    if (this != std::addressof(other)) {
      Release();
      p = other.p;
      other.p = nullptr;
    }
    return *this;
  }
  operator T *() const noexcept { return p; }
  T *operator->() const noexcept { return p; }
  T &operator*() const noexcept { return *p; }
  T **operator&() noexcept { return &p; }
  bool operator!() const noexcept { return p == nullptr; }
  bool operator==(T *other) const noexcept { return p == other; }
  bool operator!=(T *other) const noexcept { return p != other; }
  void Release() noexcept {
    T *temp = p;
    if (temp) {
      p = nullptr;
      temp->Release();
    }
  }
  void Attach(T *lp) noexcept {
    Release();
    p = lp;
  }
  T *Detach() noexcept {
    T *temp = p;
    p = nullptr;
    return temp;
  }
  HRESULT CopyTo(T **out) const noexcept {
    if (!out) return E_POINTER;
    *out = p;
    if (p) p->AddRef();
    return S_OK;
  }
  bool IsEqualObject(IUnknown *other) const noexcept {
    if (p == nullptr && other == nullptr) return true;
    if (p == nullptr || other == nullptr) return false;
    IUnknown *a = nullptr, *b = nullptr;
    p->QueryInterface(__uuidof(IUnknown), reinterpret_cast<void **>(&a));
    other->QueryInterface(__uuidof(IUnknown), reinterpret_cast<void **>(&b));
    const bool same = a == b;
    if (a) a->Release();
    if (b) b->Release();
    return same;
  }
  template <class Q> HRESULT QueryInterface(Q **out) const noexcept {
    return p->QueryInterface(__uuidof(Q), reinterpret_cast<void **>(out));
  }
  HRESULT CoCreateInstance(REFCLSID clsid, LPUNKNOWN outer = nullptr,
                           DWORD context = CLSCTX_ALL) noexcept {
    Release();
    return ::CoCreateInstance(clsid, outer, context, __uuidof(T),
                              reinterpret_cast<void **>(&p));
  }
};

template <class T> class CComHeapPtr {
public:
  T *m_pData = nullptr;
  CComHeapPtr() noexcept = default;
  explicit CComHeapPtr(T *lp) noexcept : m_pData(lp) {}
  CComHeapPtr(const CComHeapPtr &) = delete;
  CComHeapPtr &operator=(const CComHeapPtr &) = delete;
  ~CComHeapPtr() { Free(); }
  void Free() noexcept {
    CoTaskMemFree(m_pData);
    m_pData = nullptr;
  }
  operator T *() const noexcept { return m_pData; }
  T *operator->() const noexcept { return m_pData; }
  T **operator&() noexcept { return &m_pData; }
  void Attach(T *lp) noexcept {
    Free();
    m_pData = lp;
  }
  T *Detach() noexcept {
    T *temp = m_pData;
    m_pData = nullptr;
    return temp;
  }
};

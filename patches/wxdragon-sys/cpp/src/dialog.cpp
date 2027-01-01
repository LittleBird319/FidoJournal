#include <wx/wxprec.h>
#include <wx/wx.h>
#include "wxdragon.h"
#include "wx/dialog.h"

#include <cstdio>
#include <cstdlib>
// Fido: with FIDO_TRACE set to a file, every dialog shown, ended and deleted is written there
// (used by the keyboard test on the build machine to see which window does what).
extern "C" void wxd_fido_trace(const char* what, wxWindow* w, int code)
{
    static const char* path = std::getenv("FIDO_TRACE");
    if (!path) return;
    if (FILE* f = std::fopen(path, "a")) {
        wxString title = w ? w->GetLabel() : wxString("?");
        std::fprintf(f, "%lu %s '%s' %d shown=%d\n", (unsigned long)wxGetLocalTimeMillis().GetLo(), what, (const char*)title.utf8_str(), code, w ? (int)w->IsShown() : -1);
        std::fclose(f);
    }
}

extern "C" {

wxd_Dialog_t*
wxd_Dialog_Create(wxd_Window_t* parent, const char* title, wxd_Style_t style, int x, int y,
                  int width, int height)
{
    wxWindow* wx_parent = (wxWindow*)parent;
    wxString wx_title = wxString::FromUTF8(title ? title : "");

    wxPoint pos = wxd_cpp_utils::to_wx(wxd_Point{x, y});
    wxSize size = wxd_cpp_utils::to_wx(wxd_Size{width, height});

    // Create the dialog with the provided parameters
    wxDialog* dialog = new wxDialog();
    if (!dialog->Create(wx_parent, wxID_ANY, wx_title, pos, size, style)) {
        delete dialog;
        return nullptr;
    }

    return (wxd_Dialog_t*)dialog;
}

void
wxd_Dialog_SetIcon(wxd_Dialog* dlg, const wxd_Bitmap_t* bitmap)
{
    if (!dlg || !bitmap)
        return;

    wxDialog* dialog = reinterpret_cast<wxDialog*>(dlg);
    const wxBitmap* bmp = reinterpret_cast<const wxBitmap*>(bitmap);

    if (!bmp->IsOk())
        return;

    wxIcon icon;
    icon.CopyFromBitmap(*bmp);
    if (icon.IsOk()) {
        dialog->SetIcon(icon);
    }
}

int
wxd_Dialog_ShowModal(wxd_Dialog* self)
{
    if (!self)
        return wxID_NONE; // Or some other error indicator, wxDialog::ShowModal returns int
    wxDialog* dialog = (wxDialog*)self;
    // Fido: wxWidgets 3.3 doesn't show a dialog whose return code isn't 0 (in case EndModal was
    // called while it was being set up), and the code from its last EndModal stays. So a dialog shown
    // a second time (the Calendar after an event, Reminders after a new reminder, any window that
    // comes back after a problem message) returned at once with its old answer, and didn't wait:
    // the same window came back again and again, and Escape or Cancel couldn't stop it.
    dialog->SetReturnCode(0);
    wxd_fido_trace("show_modal", dialog, 0);
    int r = dialog->ShowModal();
    wxd_fido_trace("returned", (wxDialog*)self, r);
    return r;
}

void
wxd_Dialog_EndModal(wxd_Dialog* self, int retCode)
{
    if (!self)
        return;
    wxd_fido_trace("end_modal", (wxDialog*)self, retCode);
    ((wxDialog*)self)->EndModal(retCode);
}

void
wxd_Dialog_SetEscapeId(wxd_Dialog* self, int id)
{
    if (!self)
        return;
    ((wxDialog*)self)->SetEscapeId(id);
}

int
wxd_Dialog_GetEscapeId(wxd_Dialog* self)
{
    if (!self)
        return wxID_NONE;
    return ((wxDialog*)self)->GetEscapeId();
}

void
wxd_Dialog_SetAffirmativeId(wxd_Dialog* self, int id)
{
    if (!self)
        return;
    ((wxDialog*)self)->SetAffirmativeId(id);
}

int
wxd_Dialog_GetAffirmativeId(wxd_Dialog* self)
{
    if (!self)
        return wxID_OK; // Default is wxID_OK
    return ((wxDialog*)self)->GetAffirmativeId();
}

void
wxd_Dialog_SetReturnCode(wxd_Dialog* self, int retCode)
{
    if (!self)
        return;
    ((wxDialog*)self)->SetReturnCode(retCode);
}

int
wxd_Dialog_GetReturnCode(wxd_Dialog* self)
{
    if (!self)
        return 0;
    return ((wxDialog*)self)->GetReturnCode();
}

void
wxd_Dialog_SetLayoutAdaptationMode(wxd_Dialog* self, int mode)
{
    if (!self || mode < wxDIALOG_ADAPTATION_MODE_DEFAULT || mode > wxDIALOG_ADAPTATION_MODE_DISABLED)
        return;
    ((wxDialog*)self)->SetLayoutAdaptationMode(static_cast<wxDialogLayoutAdaptationMode>(mode));
}

int
wxd_Dialog_GetLayoutAdaptationMode(wxd_Dialog* self)
{
    if (!self)
        return wxDIALOG_ADAPTATION_MODE_DEFAULT;
    return ((wxDialog*)self)->GetLayoutAdaptationMode();
}

void
wxd_Dialog_EnableLayoutAdaptation(bool enable)
{
    wxDialog::EnableLayoutAdaptation(enable);
}

bool
wxd_Dialog_IsLayoutAdaptationEnabled()
{
    return wxDialog::IsLayoutAdaptationEnabled();
}

// Note: wxDialog itself is usually not created directly with a simple 'Create' function in this C API.
// Derived dialogs (like wxMessageDialog) will have their own creation functions that return a wxd_Dialog* or wxd_SpecificDialog* castable to wxd_Dialog*.
// Destruction is handled by wxd_Window_Destroy, as wxDialog inherits from wxWindow.

} // extern "C"
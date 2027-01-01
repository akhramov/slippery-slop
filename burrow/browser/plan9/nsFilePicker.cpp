/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "nsFilePicker.h"

#include "mozilla/dom/BrowsingContext.h"
#include "nsArrayEnumerator.h"
#include "nsDirectoryServiceDefs.h"
#include "nsDirectoryServiceUtils.h"
#include "nsIPromptService.h"
#include "nsNetUtil.h"
#include "nsServiceManagerUtils.h"
#include "nsThreadUtils.h"
#include "rio.h"

using namespace mozilla;

NS_IMPL_ISUPPORTS(nsFilePicker, nsIFilePicker)

void nsFilePicker::InitNative(nsIWidget*, const nsAString& aTitle) {
  mTitle = aTitle;
}

NS_IMETHODIMP nsFilePicker::GetDefaultString(nsAString& aName) {
  aName = mName;
  return NS_OK;
}

NS_IMETHODIMP nsFilePicker::SetDefaultString(const nsAString& aName) {
  mName = aName;
  return NS_OK;
}

NS_IMETHODIMP nsFilePicker::GetDefaultExtension(nsAString& aExtension) {
  aExtension = mExtension;
  return NS_OK;
}

NS_IMETHODIMP nsFilePicker::SetDefaultExtension(const nsAString& aExtension) {
  mExtension = aExtension;
  return NS_OK;
}

NS_IMETHODIMP nsFilePicker::GetFile(nsIFile** aFile) {
  NS_ENSURE_ARG_POINTER(aFile);
  nsCOMPtr<nsIFile> file = mFiles.SafeObjectAt(0);
  file.forget(aFile);
  return NS_OK;
}

NS_IMETHODIMP nsFilePicker::GetFileURL(nsIURI** aURL) {
  NS_ENSURE_ARG_POINTER(aURL);
  *aURL = nullptr;
  nsIFile* file = mFiles.SafeObjectAt(0);
  return file ? NS_NewFileURI(aURL, file) : NS_OK;
}

NS_IMETHODIMP nsFilePicker::GetFiles(nsISimpleEnumerator** aFiles) {
  return NS_NewArrayEnumerator(aFiles, mFiles, NS_GET_IID(nsIFile));
}

NS_IMETHODIMP nsFilePicker::Open(nsIFilePickerShownCallback* aCallback) {
  if (MaybeBlockFilePicker(aCallback)) {
    return NS_OK;
  }
  // The caller expects to go on before it hears the result.
  return NS_DispatchToMainThread(NS_NewRunnableFunction(
      "nsFilePicker::Open",
      [self = RefPtr{this}, callback = nsCOMPtr{aCallback}]()
          MOZ_CAN_RUN_SCRIPT_BOUNDARY {
            ResultCode result = self->Ask();
            if (callback) {
              callback->Done(result);
            }
          }));
}

static void Assign(void* aTo, const char* aText, size_t aLength) {
  static_cast<nsCString*>(aTo)->Assign(aText, aLength);
}

// What the answers mean is in rio/src/choose.rs.
nsIFilePicker::ResultCode nsFilePicker::Ask() {
  mFiles.Clear();
  nsCOMPtr<nsIPromptService> prompt = do_GetService("@mozilla.org/prompter;1");
  nsCOMPtr<nsIFile> start = mDisplayDirectory;
  if (!start) {
    NS_GetSpecialDirectory(NS_OS_HOME_DIR, getter_AddRefs(start));
  }
  if (!prompt || !start) {
    return returnCancel;
  }
  nsAutoString utf16;
  start->GetPath(utf16);
  NS_ConvertUTF16toUTF8 folder(utf16);
  NS_ConvertUTF16toUTF8 name(mName);
  nsAutoCString answer;
  rio_choose_suggestion(mMode, folder.get(), folder.Length(), name.get(),
                        name.Length(), Assign,
                        static_cast<nsCString*>(&answer));

  RefPtr<dom::BrowsingContext> context = mBrowsingContext->Top();
  const auto kModal = nsIPromptService::MODAL_TYPE_WINDOW;
  RecordLastShownTime();
  while (true) {
    char16_t* value = ToNewUnicode(NS_ConvertUTF8toUTF16(answer));
    bool check = false;
    bool ok = false;
    nsresult rv = prompt->PromptBC(
        context, kModal, mTitle.get(),
        mMode == modeGetFolder ? u"Folder:" : u"File:", &value, nullptr, &check,
        &ok);
    if (value) {
      CopyUTF16toUTF8(nsDependentString(value), answer);
      free(value);
    }
    if (NS_FAILED(rv) || !ok || IsPickerInputProtected()) {
      return returnCancel;
    }

    nsAutoCString path;
    bool exists = false;
    if (const char* wrong = rio_choose(mMode, folder.get(), folder.Length(),
                                       answer.get(), answer.Length(), &exists,
                                       Assign, static_cast<nsCString*>(&path))) {
      rv = prompt->AlertBC(context, kModal, mTitle.get(),
                           NS_ConvertASCIItoUTF16(wrong).get());
      NS_ENSURE_SUCCESS(rv, returnCancel);
      continue;
    }
    if (mMode == modeSave && exists) {
      bool replace = false;
      rv = prompt->ConfirmBC(context, kModal, mTitle.get(),
                             u"There is such a file already. Replace it?",
                             &replace);
      NS_ENSURE_SUCCESS(rv, returnCancel);
      if (!replace) {
        continue;
      }
    }
    nsCOMPtr<nsIFile> file;
    rv = NS_NewNativeLocalFile(path, getter_AddRefs(file));
    NS_ENSURE_SUCCESS(rv, returnCancel);
    mFiles.AppendObject(file);
    return exists && mMode == modeSave ? returnReplace : returnOK;
  }
}

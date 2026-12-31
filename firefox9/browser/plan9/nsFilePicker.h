/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef nsFilePicker_h_
#define nsFilePicker_h_

#include "nsBaseFilePicker.h"
#include "nsCOMArray.h"

// Rio has no dialog for files, so this asks for the path.
class nsFilePicker final : public nsBaseFilePicker {
 public:
  NS_DECL_ISUPPORTS

  NS_IMETHOD Open(nsIFilePickerShownCallback* aCallback) override;
  NS_IMETHOD AppendFilter(const nsAString&, const nsAString&) override {
    return NS_OK;
  }
  NS_IMETHOD GetDefaultString(nsAString& aName) override;
  NS_IMETHOD SetDefaultString(const nsAString& aName) override;
  NS_IMETHOD GetDefaultExtension(nsAString& aExtension) override;
  NS_IMETHOD SetDefaultExtension(const nsAString& aExtension) override;
  NS_IMETHOD GetFile(nsIFile** aFile) override;
  NS_IMETHOD GetFileURL(nsIURI** aURL) override;
  NS_IMETHOD GetFiles(nsISimpleEnumerator** aFiles) override;

 private:
  ~nsFilePicker() override = default;
  void InitNative(nsIWidget*, const nsAString& aTitle) override;
  MOZ_CAN_RUN_SCRIPT ResultCode Ask();

  nsString mTitle;
  nsString mName;
  nsString mExtension;
  nsCOMArray<nsIFile> mFiles;
};

#endif

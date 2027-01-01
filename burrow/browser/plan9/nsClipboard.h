/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_nsClipboard_h
#define widget_plan9_nsClipboard_h

#include "nsBaseClipboard.h"

// Rio's snarf buffer, which has nothing but text.
class nsClipboard final : public nsBaseClipboard {
 public:
  nsClipboard();

 protected:
  NS_IMETHOD SetNativeClipboardData(nsITransferable*, ClipboardType) override;
  mozilla::Result<nsCOMPtr<nsISupports>, nsresult> GetNativeClipboardData(
      const nsACString& aFlavor, ClipboardType, uint64_t aThreshold) override;
  nsresult EmptyNativeClipboardData(ClipboardType) override;
  mozilla::Result<int32_t, nsresult> GetNativeClipboardSequenceNumber(
      ClipboardType) override;
  mozilla::Result<bool, nsresult> HasNativeClipboardDataMatchingFlavors(
      const nsTArray<nsCString>& aFlavors, ClipboardType) override;

 private:
  ~nsClipboard() = default;
  // Rio does not say when the text changes, so we compare.
  nsCString mSeen;
  int32_t mSequence = 0;
};

#endif

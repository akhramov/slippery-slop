/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "nsClipboard.h"

#include "mozilla/dom/ClipboardBinding.h"
#include "nsComponentManagerUtils.h"
#include "nsISupportsPrimitives.h"
#include "nsITransferable.h"
#include "nsXPCOM.h"
#include "rio.h"

using namespace mozilla;

static nsCString ReadSnarf() {
  nsCString text;
  rio_read_snarf(
      [](void* aTo, const char* aText, size_t aLength) {
        static_cast<nsCString*>(aTo)->Assign(aText, aLength);
      },
      &text);
  return text;
}

nsClipboard::nsClipboard()
    : nsBaseClipboard(dom::ClipboardCapabilities(false, false, false)) {}

NS_IMETHODIMP
nsClipboard::SetNativeClipboardData(nsITransferable* aTransferable,
                                    ClipboardType) {
  nsCOMPtr<nsISupports> data;
  nsresult rv = aTransferable->GetTransferData(kTextMime, getter_AddRefs(data));
  NS_ENSURE_SUCCESS(rv, rv);
  nsCOMPtr<nsISupportsString> text = do_QueryInterface(data);
  NS_ENSURE_TRUE(text, NS_ERROR_FAILURE);
  nsAutoString utf16;
  text->GetData(utf16);
  NS_ConvertUTF16toUTF8 utf8(utf16);
  rio_write_snarf(utf8.get(), utf8.Length());
  return NS_OK;
}

Result<nsCOMPtr<nsISupports>, nsresult> nsClipboard::GetNativeClipboardData(
    const nsACString& aFlavor, ClipboardType, uint64_t aThreshold) {
  if (!aFlavor.EqualsLiteral(kTextMime)) {
    return nsCOMPtr<nsISupports>{};
  }
  NS_ConvertUTF8toUTF16 text(ReadSnarf());
  if (text.IsEmpty()) {
    return nsCOMPtr<nsISupports>{};
  }
  if (aThreshold && text.Length() > aThreshold) {
    return Err(NS_ERROR_CLIPBOARD_TOO_BIG);
  }
  nsCOMPtr<nsISupportsString> data =
      do_CreateInstance(NS_SUPPORTS_STRING_CONTRACTID);
  data->SetData(text);
  return nsCOMPtr<nsISupports>(std::move(data));
}

// A snarf buffer cannot be emptied by itself, but writing replaces it.
nsresult nsClipboard::EmptyNativeClipboardData(ClipboardType) { return NS_OK; }

Result<int32_t, nsresult> nsClipboard::GetNativeClipboardSequenceNumber(
    ClipboardType) {
  nsCString text = ReadSnarf();
  if (text != mSeen) {
    mSeen = std::move(text);
    mSequence++;
  }
  return mSequence;
}

Result<bool, nsresult> nsClipboard::HasNativeClipboardDataMatchingFlavors(
    const nsTArray<nsCString>& aFlavors, ClipboardType) {
  return aFlavors.Contains(nsLiteralCString(kTextMime)) &&
         !ReadSnarf().IsEmpty();
}

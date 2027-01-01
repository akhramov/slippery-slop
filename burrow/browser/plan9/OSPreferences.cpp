/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "OSPreferences.h"

using namespace mozilla::intl;

OSPreferences::OSPreferences() = default;

// 9front has no setting for the language. LANG may say one.
bool OSPreferences::ReadSystemLocales(nsTArray<nsCString>& aLocaleList) {
  const char* lang = getenv("LANG");
  nsAutoCString tag(lang && *lang ? lang : "en-US");
  if (!CanonicalizeLanguageTag(tag)) {
    tag.AssignLiteral("en-US");
  }
  aLocaleList.AppendElement(tag);
  return true;
}

bool OSPreferences::ReadRegionalPrefsLocales(nsTArray<nsCString>& aLocaleList) {
  return ReadSystemLocales(aLocaleList);
}

bool OSPreferences::ReadDateTimePattern(DateTimeFormatStyle aDateStyle,
                                        DateTimeFormatStyle aTimeStyle,
                                        const nsACString& aLocale,
                                        nsACString& aRetVal) {
  nsAutoCString skeleton;
  return GetDateTimeSkeletonForStyle(aDateStyle, aTimeStyle, aLocale,
                                     skeleton) &&
         GetPatternForSkeleton(skeleton, aLocale, aRetVal);
}

void OSPreferences::RemoveObservers() {}

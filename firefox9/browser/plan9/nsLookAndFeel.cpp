/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "nsLookAndFeel.h"

#include "gfxFont.h"
#include "gfxFontConstants.h"
#include "mozilla/FontPropertyTypes.h"
#include "nsIAlertsService.h"
#include "nsStyleConsts.h"

using namespace mozilla;

nsresult nsLookAndFeel::NativeGetColor(ColorID aID, ColorScheme aScheme,
                                       nscolor& aResult) {
  aResult = GetStandinForNativeColor(aID, aScheme);
  return NS_OK;
}

nsresult nsLookAndFeel::NativeGetInt(IntID aID, int32_t& aResult) {
  switch (aID) {
    case IntID::CaretBlinkTime:
      aResult = 567;
      break;
    case IntID::CaretWidth:
    case IntID::SelectTextfieldsOnKeyFocus:
    case IntID::SkipNavigatingDisabledMenuItem:
      aResult = 1;
      break;
    case IntID::SubmenuDelay:
      aResult = 200;
      break;
    case IntID::DragThresholdX:
    case IntID::DragThresholdY:
      aResult = 4;
      break;
    case IntID::ScrollArrowStyle:
      aResult = eScrollArrow_None;
      break;
    case IntID::ScrollButtonMiddleMouseButtonAction:
    case IntID::ScrollButtonRightMouseButtonAction:
    case IntID::TreeScrollLinesMax:
      aResult = 3;
      break;
    case IntID::TreeOpenDelay:
    case IntID::TreeCloseDelay:
      aResult = 1000;
      break;
    case IntID::TreeLazyScrollDelay:
      aResult = 150;
      break;
    case IntID::TreeScrollDelay:
      aResult = 100;
      break;
    case IntID::AlertNotificationOrigin:
      aResult = NS_ALERT_TOP;
      break;
    case IntID::IMERawInputUnderlineStyle:
    case IntID::IMESelectedRawTextUnderlineStyle:
    case IntID::IMEConvertedTextUnderlineStyle:
    case IntID::IMESelectedConvertedTextUnderline:
      aResult = static_cast<int32_t>(StyleTextDecorationStyle::Solid);
      break;
    case IntID::SpellCheckerUnderlineStyle:
      aResult = static_cast<int32_t>(StyleTextDecorationStyle::Dotted);
      break;
    case IntID::PrimaryPointerCapabilities:
    case IntID::AllPointerCapabilities:
      aResult = static_cast<int32_t>(PointerCapabilities::Fine |
                                     PointerCapabilities::Hover);
      break;
    case IntID::ScrollButtonLeftMouseButtonAction:
    case IntID::MenusCanOverlapOSBar:
    case IntID::UseOverlayScrollbars:
    case IntID::AllowOverlayScrollbarsOverlap:
    case IntID::UseAccessibilityTheme:
    case IntID::ScrollToClick:
    case IntID::MenuBarDrag:
    case IntID::ChosenMenuItemsShouldBlink:
    case IntID::ScrollbarButtonAutoRepeatBehavior:
    case IntID::SwipeAnimationEnabled:
    case IntID::ScrollbarDisplayOnMouseMove:
    case IntID::ScrollbarFadeBeginDelay:
    case IntID::ScrollbarFadeDuration:
    case IntID::ContextMenuOffsetVertical:
    case IntID::ContextMenuOffsetHorizontal:
    case IntID::SystemUsesDarkTheme:
    case IntID::PrefersReducedMotion:
    case IntID::PrefersReducedTransparency:
    case IntID::InvertedColors:
      aResult = 0;
      break;
    default:
      aResult = 0;
      return NS_ERROR_FAILURE;
  }
  return NS_OK;
}

nsresult nsLookAndFeel::NativeGetFloat(FloatID aID, float& aResult) {
  if (aID == FloatID::IMEUnderlineRelativeSize ||
      aID == FloatID::SpellCheckerUnderlineRelativeSize) {
    aResult = 1.0f;
    return NS_OK;
  }
  aResult = -1.0f;
  return NS_ERROR_FAILURE;
}

bool nsLookAndFeel::NativeGetFont(FontID, nsString& aFontName,
                                  gfxFontStyle& aFontStyle) {
  aFontStyle.style = FontSlantStyle::NORMAL;
  aFontStyle.weight = FontWeight::NORMAL;
  aFontStyle.stretch = FontStretch::NORMAL;
  aFontStyle.size = 14;
  aFontStyle.systemFont = true;
  aFontName.AssignLiteral("sans-serif");
  return true;
}

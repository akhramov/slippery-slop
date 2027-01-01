/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#include "nsWidgetFactory.h"

#include "HeadlessClipboard.h"
#include "HeadlessSound.h"
#include "MediaKeysEventSourceFactory.h"
#include "Theme.h"
#include "mozilla/Components.h"
#include "mozilla/WidgetUtils.h"
#include "nsAppShell.h"
#include "nsAppShellSingleton.h"
#include "nsClipboard.h"
#include "nsIBidiKeyboard.h"
#include "nsIWidget.h"
#include "gfxPlatform.h"
#include "nsLookAndFeel.h"
#include "nsWindow.h"

using namespace mozilla;
using namespace mozilla::widget;

NS_IMPL_COMPONENT_FACTORY(nsIClipboard) {
  if (gfxPlatform::IsHeadless()) {
    return MakeAndAddRef<HeadlessClipboard>().downcast<nsISupports>();
  }
  return MakeAndAddRef<nsClipboard>().downcast<nsISupports>();
}

NS_IMPL_COMPONENT_FACTORY(nsISound) {
  return MakeAndAddRef<HeadlessSound>().downcast<nsISupports>();
}

void nsWidgetPlan9ModuleCtor() { nsAppShellInit(); }

void nsWidgetPlan9ModuleDtor() {
  WidgetUtils::Shutdown();
  nsLookAndFeel::Shutdown();
  nsAppShellShutdown();
}

already_AddRefed<nsIWidget> nsIWidget::CreateTopLevelWindow() {
  if (gfxPlatform::IsHeadless()) {
    return CreateHeadlessWidget();
  }
  return MakeAndAddRef<nsWindow>();
}

already_AddRefed<nsIWidget> nsIWidget::CreateChildWindow() {
  return CreateTopLevelWindow();
}

already_AddRefed<Theme> do_CreateNativeThemeDoNotUseDirectly() {
  return do_AddRef(new Theme(Theme::ScrollbarStyle()));
}

namespace {
class BidiKeyboard final : public nsIBidiKeyboard {
 public:
  NS_DECL_ISUPPORTS
  NS_IMETHOD Reset() override { return NS_OK; }
  NS_IMETHOD IsLangRTL(bool*) override { return NS_ERROR_NOT_IMPLEMENTED; }
  NS_IMETHOD GetHaveBidiKeyboards(bool*) override {
    return NS_ERROR_NOT_IMPLEMENTED;
  }

 private:
  ~BidiKeyboard() = default;
};
NS_IMPL_ISUPPORTS(BidiKeyboard, nsIBidiKeyboard)
}  // namespace

already_AddRefed<nsIBidiKeyboard> nsIWidget::CreateBidiKeyboardInner() {
  return do_AddRef(new BidiKeyboard());
}

namespace mozilla::widget {
mozilla::dom::MediaControlKeySource* CreateMediaControlKeySource() {
  return nullptr;
}
}  // namespace mozilla::widget

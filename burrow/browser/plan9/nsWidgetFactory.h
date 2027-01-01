/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_nsWidgetFactory_h
#define widget_plan9_nsWidgetFactory_h

#include "nsID.h"
#include "nsUserIdleService.h"
#include "nscore.h"

nsresult nsAppShellConstructor(const nsIID& iid, void** result);

void nsWidgetPlan9ModuleCtor();
void nsWidgetPlan9ModuleDtor();

class nsUserIdleServicePlan9 final : public nsUserIdleService {
 public:
  // Nothing on 9front tells when the user last did something.
  bool PollIdleTime(uint32_t*) override { return false; }

  static already_AddRefed<nsUserIdleService> Get() {
    RefPtr<nsUserIdleService> service = GetInstance();
    if (!service) {
      service = new nsUserIdleServicePlan9();
    }
    return service.forget();
  }
};

#endif

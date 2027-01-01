/**
 * The alert strip where it has little room: what only a browser can say, since
 * it is the style sheet's. However narrow the window and however long a
 * device's name, what is wrong is readable, no button lies on another, and the
 * dialog that answers an alert names it in full. What the strip does is
 * `local-alerts.spec.ts`'s and the unit tests'.
 */

import type { Locator, Page } from '@playwright/test';
import { expect, test, watchConsole } from './support/app';
import { Backend } from './support/backend';

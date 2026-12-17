import { bootstrapApplication } from '@angular/platform-browser';
// The <softwarity-projects> menu, bundled rather than fetched from a CDN at
// run time: Dependabot follows its version.
import '@softwarity/projects';
import { AppComponent } from './app/app.component';
import { appConfig } from './app/app.config';

bootstrapApplication(AppComponent, appConfig).catch((err) => console.error(err));

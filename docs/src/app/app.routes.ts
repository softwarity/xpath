import { Routes } from '@angular/router';

export const routes: Routes = [
  {
    path: '',
    pathMatch: 'full',
    loadComponent: () => import('./pages/getting-started.component').then((m) => m.GettingStartedComponent),
  },
  {
    path: 'language',
    loadComponent: () => import('./pages/language.component').then((m) => m.LanguageComponent),
  },
  {
    path: 'api',
    loadComponent: () => import('./pages/api.component').then((m) => m.ApiComponent),
  },
  {
    path: 'safety',
    loadComponent: () => import('./pages/safety.component').then((m) => m.SafetyComponent),
  },
  {
    path: 'conformance',
    loadComponent: () => import('./pages/conformance.component').then((m) => m.ConformanceComponent),
  },
  {
    path: 'performance',
    loadComponent: () => import('./pages/performance.component').then((m) => m.PerformanceComponent),
  },
  { path: '**', redirectTo: '' },
];

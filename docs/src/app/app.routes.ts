import { Routes } from '@angular/router';

export const routes: Routes = [
  {
    path: '',
    title: 'Getting started · xpath',
    pathMatch: 'full',
    loadComponent: () => import('./pages/getting-started.component').then((m) => m.GettingStartedComponent),
  },
  {
    path: 'language',
    title: 'XPath 1.0 · xpath',
    loadComponent: () => import('./pages/language.component').then((m) => m.LanguageComponent),
  },
  {
    path: 'api',
    title: 'API · xpath',
    loadComponent: () => import('./pages/api.component').then((m) => m.ApiComponent),
  },
  {
    path: 'safety',
    title: 'Untrusted input · xpath',
    loadComponent: () => import('./pages/safety.component').then((m) => m.SafetyComponent),
  },
  {
    path: 'conformance',
    title: 'Conformance · xpath',
    loadComponent: () => import('./pages/conformance.component').then((m) => m.ConformanceComponent),
  },
  {
    path: 'performance',
    title: 'Performance · xpath',
    loadComponent: () => import('./pages/performance.component').then((m) => m.PerformanceComponent),
  },
  {
    path: 'comparison',
    title: 'Comparison · xpath',
    loadComponent: () => import('./pages/comparison.component').then((m) => m.ComparisonComponent),
  },
  { path: '**', redirectTo: '' },
];

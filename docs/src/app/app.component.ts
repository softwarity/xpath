import { Component, CUSTOM_ELEMENTS_SCHEMA, DestroyRef, inject } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { filter, skip } from 'rxjs';
import { NavigationEnd, Router, RouterOutlet, RouterLink, RouterLinkActive } from '@angular/router';
import { MatIconModule } from '@angular/material/icon';

interface DocLink {
  path: string;
  label: string;
  icon: string;
}

@Component({
  selector: 'app-root',
  imports: [RouterOutlet, RouterLink, RouterLinkActive, MatIconModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './app.component.html',
  styleUrl: './app.component.scss',
})
export class AppComponent {
  constructor() {
    // After a navigation (not the first page load), the content takes the
    // focus, so that a screen reader reads the new page.
    inject(Router)
      .events.pipe(
        filter((e) => e instanceof NavigationEnd),
        skip(1),
        takeUntilDestroyed(inject(DestroyRef)),
      )
      .subscribe(() => document.getElementById('content')?.focus({ preventScroll: true }));
  }

  /** The skip link: focus the content without changing the route. */
  protected skipToContent(event: Event): void {
    event.preventDefault();
    document.getElementById('content')?.focus();
  }

  protected readonly links: DocLink[] = [
    { path: '/', label: 'Getting started', icon: 'rocket_launch' },
    { path: '/language', label: 'XPath 1.0', icon: 'account_tree' },
    { path: '/api', label: 'API', icon: 'code' },
    { path: '/safety', label: 'Untrusted input', icon: 'shield' },
    { path: '/conformance', label: 'Conformance', icon: 'fact_check' },
    { path: '/performance', label: 'Performance', icon: 'speed' },
    { path: '/comparison', label: 'Comparison', icon: 'compare_arrows' },
  ];
}

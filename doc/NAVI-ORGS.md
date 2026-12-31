# NAVI Orgs — Product Identity and Rebrand Direction

**Status:** Approved by owner  
**Decision date:** 2026-12-27  
**Former working name:** Helmclip  
**Foundation:** Custom fork of [Paperclip](https://github.com/paperclipai/paperclip)  
**Repository:** [NAVI-Stack/NAVI-Orgs](https://github.com/NAVI-Stack/NAVI-Orgs)

## Decision

**NAVI Orgs** is the official product name. It replaces **Helmclip** as the name of our Paperclip-derived application.

**NAVI Teams** is *not* the application name. **Teams** are groups within an organization, not a synonym for the overall product. A NAVI Orgs installation may manage multiple organizations; an organization may contain teams, agents and their assigned work.

This decision covers the product identity, not a forced rename of every upstream code identifier.

## Position in the NAVI ecosystem

NAVI Orgs is the **standalone AI-organization management and coordination product** in the NAVI ecosystem. It manages organizations, agent workforces, hierarchies, projects, goals, tasks, delegation, permissions, approvals, budgets and operational history.

Keep it a separate application with its own server, runtime concerns and data model. It may connect to NaviD and share sensible parts of the NAVI UI/design system through stable interfaces. Do not move its implementation into NaviD as a side effect of rebranding.

Use the existing Paperclip company-scoped control-plane semantics until an explicitly scoped change says otherwise. Product language can say "organization"; do not silently change database schema, API contracts or migration history.

## Rebrand implementation handoff

### User-facing identity — first

- Set the visible product name to **NAVI Orgs** in the application header, metadata, title, landing/first-run surfaces, app settings, release notes and owned documentation.
- Replace *Helmclip* branding and owned *Paperclip* branding where appropriate.
- Update README so it describes **NAVI Orgs**, its NAVI ecosystem relationship and its Paperclip origin accurately.
- Use **Teams** for the feature/grouping within the organization. Preserve distinctions between organization, team, agent, task, project and role.

### Technical identifiers — selective, not wholesale

- Inventory `paperclip`, `paperclipai`, `helmclip` and related strings in package names, CLI commands, environment variables, database tables, API routes, plugin/adapter contracts, imports, distribution artifacts and integrations.
- Keep identifiers that are part of upstream compatibility, public APIs, stored data, imports or package publishing **until a migration path is justified**. Do not mechanically replace them.
- Keep the ability to merge/rebase upstream security fixes without unnecessary rebrand-induced conflicts.
- Preserve licenses, copyright, fork attribution, and relevant upstream links. Do not present upstream code or documentation as original NAVI work.

### Acceptance for rebrand execution

- NAVI Orgs appears consistently in the user-visible app and owned product docs.
- The README states the fork relationship and links to the upstream Paperclip project.
- Teams remains a subordinate concept in the product, not the product's brand.
- Existing apps, adapters, data, configuration and developer commands retain compatibility.
- Any intentionally unrenamed internals are left intact or briefly documented, not treated as unfinished branding by default.
- Validate the actual user-facing app, not just string searches. No new authorization or project-management layers are needed.

## Boundaries

This approval does **not** authorize merging NAVI Orgs into NaviD, rebuilding its orchestration engine, implementing a new tenancy model or performing unrelated architecture work. Keep the first pass focused on product-facing branding, compatibility and accurate attribution.

## Source of truth

Owner decision in the NAVI Ecosystem conversation, 2026-12-27. This document records that decision for contributors and coding agents; `doc/GOAL.md`, `doc/PRODUCT.md`, the code and tests still describe existing upstream behavior until deliberately updated.

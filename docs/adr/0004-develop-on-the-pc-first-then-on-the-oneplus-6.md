# 0004. Develop on the PC first then on the OnePlus 6

- Status: accepted
- Date: 2026-12-22
- Decided by: Germán
- Source: PRD, "Decisiones de partida" and "Plataformas y kernel"

## Context

The phone needs kernel changes and has to be bought. The CachyOS PC already has almost every driver.

## Decision

Development starts on the PC. The MVP phone is a OnePlus 6 with Nura. Its kernel options go to Nura as a merge request, with our own fork as the fallback. Droidian comes later.

## Consequences

Work does not wait for the phone, but version 0.1 does need it.

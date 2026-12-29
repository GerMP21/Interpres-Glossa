# Spec Delta

## ADDED Requirements

### Requirement: Watched edges

Glossa SHALL show the edges of the chosen lines as they arrive, with the losses always visible, and SHALL offer it only for bridges that announce them.

#### Scenario: Losses

- **WHEN** edges are lost while they are shown
- **THEN** a mark appears at that point of the list, and the total stays visible

#### Scenario: Bridge without edges

- **WHEN** the bridge does not announce edges
- **THEN** Glossa offers the periodic reading with its warning, as before

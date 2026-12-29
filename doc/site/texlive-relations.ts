export {};

/** How a package stands to a command, in the words of every list that says so. */
type Relation =
  | { is: 'defines' }
  | { is: 'redefines'; file: string; line: number }
  | { is: 'described'; analyzed: boolean };

function said(name: string, relation: Relation): string {
  switch (relation.is) {
    case 'defines': return `defines ${name}`;
    case 'redefines': return `redefines ${name}, ${relation.file}:${relation.line}`;
    case 'described': return `${name} named in its description${relation.analyzed ? '' : ', not analyzed yet'}`;
  }
}

declare global {
  type Relation_ = Relation;
  interface Window { satexRelations: { said: typeof said } }
}

self.satexRelations = { said };

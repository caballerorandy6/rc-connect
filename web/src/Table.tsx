import type { ReactNode } from "react";

interface TableProps {
  title: string;
  help?: string;
  empty: string;
  head: string[];
  /** Columna con texto largo, que puede ocupar varias líneas. */
  textColumn?: string;
  /** Cada fila empieza por su clave, que no se muestra. */
  rows: [string, ...ReactNode[]][];
}

export function Table({ title, help, empty, head, textColumn, rows }: TableProps) {
  return (
    <section>
      <h2>{title}</h2>
      {help && <p className="help">{help}</p>}
      {rows.length === 0 ? (
        <p className="message">{empty}</p>
      ) : (
        <div className="table" role="region" aria-label={title} tabIndex={0}>
          <table>
            <thead>
              <tr>
                {head.map((label) => (
                  <th key={label} scope="col">
                    {label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map(([key, ...cells]) => (
                <tr key={key}>
                  {cells.map((cell, index) => (
                    <td key={head[index]} className={head[index] === textColumn ? "text" : undefined}>
                      {cell}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

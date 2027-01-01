/** One line of the price list that is charged once: a name and a price. */

import { useState } from 'react';
import type { PricedCharge } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { toast } from '@/design/Toast';
import { AmountField } from './AmountField';
import { named } from './bidi';
import { useCurrencies, useSaveCharge } from './data';
import { digitsOf, formatMoney, parseAmount } from './money';
import { Refused } from './Refused';
import styles from './isp.module.css';

export interface ChargeDialogProps {
  open: boolean;
  /** Null for a new one. */
  charge: PricedCharge | null;
  onClose: () => void;
}

export function ChargeDialog({ open, ...rest }: ChargeDialogProps) {
  return open ? <Charge key={rest.charge?.id ?? ''} {...rest} /> : null;
}

function Charge({ charge, onClose }: Omit<ChargeDialogProps, 'open'>) {
  const currencies = useCurrencies().data ?? [];
  const save = useSaveCharge();
  const [name, setName] = useState(charge?.name ?? '');
  const [amount, setAmount] = useState(charge?.price.text ?? '');
  const [picked, setPicked] = useState<string | null>(charge?.price.currency ?? null);
  const currency = picked ?? currencies[0]?.code ?? '';
  const digits = digitsOf(currencies, currency);
  const parsed = digits === undefined ? null : parseAmount(amount, currency, digits);
  const given = parsed?.ok && parsed.amount.minor > 0 ? parsed.amount.input : null;

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={charge ? `Edit ${named(charge.name)}` : 'Add a single charge'}
      description="Something that is charged once. Bills it is already on keep the price they were written with."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={save.isPending}
            disabled={name.trim() === '' || given === null}
            onClick={() => {
              if (given === null) return;
              save.mutate(
                { ...(charge ? { id: charge.id } : {}), name: name.trim(), price: given },
                {
                  onSuccess: (saved) => {
                    toast.success(`${named(saved.charge.name)} is ${formatMoney(saved.charge.price)}`);
                    onClose();
                  },
                },
              );
            }}
          >
            {charge ? 'Save' : 'Add the charge'}
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={save.error} />
        <Field label="What for" required hint="This is what the line on the bill says.">
          <Input
            data-autofocus
            value={name}
            placeholder="Installation"
            onChange={(event) => setName(event.target.value)}
          />
        </Field>
        <AmountField
          label="Price"
          required
          value={amount}
          onChange={setAmount}
          currency={currency}
          onCurrencyChange={setPicked}
          currencies={currencies}
          error={parsed?.ok && parsed.amount.minor <= 0 ? 'More than nothing.' : undefined}
        />
      </div>
    </Dialog>
  );
}

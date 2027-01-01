/**
 * Something to charge a customer for once: it waits for their next bill and
 * is on that one only. From the price list or written by hand.
 */

import { useState } from 'react';
import type { Customer } from '@/api/types/isp';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { toast } from '@/design/Toast';
import { AmountField } from './AmountField';
import { named } from './bidi';
import { ChargeChoice } from './ChargeChoice';
import { useAddToNextBill, useCurrencies } from './data';
import { digitsOf, formatMoney, parseAmount } from './money';
import { Refused } from './Refused';
import styles from './isp.module.css';

export interface NextBillDialogProps {
  open: boolean;
  customer: Pick<Customer, 'id' | 'name' | 'currency'>;
  onClose: () => void;
}

export function NextBillDialog({ open, ...rest }: NextBillDialogProps) {
  return open ? <NextBill {...rest} /> : null;
}

function NextBill({ customer, onClose }: Omit<NextBillDialogProps, 'open'>) {
  const currencies = useCurrencies().data ?? [];
  const add = useAddToNextBill();
  const [description, setDescription] = useState('');
  const [amount, setAmount] = useState('');
  const digits = digitsOf(currencies, customer.currency);
  const parsed = digits === undefined ? null : parseAmount(amount, customer.currency, digits);
  const given = parsed?.ok && parsed.amount.minor > 0 ? parsed.amount.input : null;

  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title={`Charge ${named(customer.name)} once`}
      description="It waits for the next bill that is drafted for them, and is on that one only."
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            loading={add.isPending}
            disabled={description.trim() === '' || given === null}
            onClick={() => {
              if (given === null) return;
              add.mutate(
                { customer_id: customer.id, description: description.trim(), amount: given },
                {
                  onSuccess: (next) => {
                    toast.success(
                      `${named(next.charge.description)}, ${formatMoney(next.charge.amount)}, is on their next bill`,
                    );
                    onClose();
                  },
                },
              );
            }}
          >
            Put it on the next bill
          </Button>
        </>
      }
    >
      <div className={styles.form}>
        <Refused error={add.error} />
        <ChargeChoice
          currency={customer.currency}
          onChoose={(charge) => {
            setDescription(charge.name);
            setAmount(charge.price.text);
          }}
        />
        <Field label="What for" required>
          <Input
            data-autofocus
            value={description}
            placeholder="Installation"
            onChange={(event) => setDescription(event.target.value)}
          />
        </Field>
        <AmountField
          label="Amount"
          required
          value={amount}
          onChange={setAmount}
          currency={customer.currency}
          currencies={currencies}
          error={
            parsed?.ok && parsed.amount.minor <= 0
              ? 'More than nothing. What they no longer owe is a credit note.'
              : undefined
          }
        />
      </div>
    </Dialog>
  );
}

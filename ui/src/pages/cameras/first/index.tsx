import { useState } from 'react';
import { useNavigate } from 'react-router';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Button } from '@/design/Button';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { AddDialog } from '../add/AddDialog';
import { FIRST } from '../words/first';
import { LIST } from '../words/list';
import { FirstSteps } from './FirstSteps';

export default function FirstPage() {
  const navigate = useNavigate();
  const [adding, setAdding] = useState(false);
  usePageHeader({ title: FIRST.title, breadcrumbs: [{ label: LIST.title, to: '/cameras' }] });
  return (
    <Page>
      <Toolbar>
        <ToolbarSpacer />
        <Button onClick={() => void navigate('/cameras')}>{FIRST.toList}</Button>
      </Toolbar>
      <FirstSteps onAdd={() => setAdding(true)} />
      {adding && <AddDialog onClose={() => setAdding(false)} />}
    </Page>
  );
}

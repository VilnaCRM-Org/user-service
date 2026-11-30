<?php

declare(strict_types=1);

namespace App\User\Application\EventSubscriber;

use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Event\EmailChangedEvent;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

/**
 * Tells the OLD address that the account moved to the new one.
 */
final readonly class EmailChangedEventSubscriber implements
    DomainEventSubscriberInterface
{
    public function __construct(
        private MailerInterface $mailer,
        private EmailFactoryInterface $emailFactory,
        private TranslatorInterface $translator,
    ) {
    }

    public function __invoke(EmailChangedEvent $event): void
    {
        $this->mailer->send($this->emailFactory->create(
            $event->oldEmail,
            $this->translator->trans('email_change.completed.subject'),
            $this->translator->trans(
                'email_change.completed.text',
                ['newEmail' => $event->newEmail]
            ),
            'email/confirm.html.twig'
        ));
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{EmailChangedEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [EmailChangedEvent::class];
    }
}

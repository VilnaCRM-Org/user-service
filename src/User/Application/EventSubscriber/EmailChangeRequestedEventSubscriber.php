<?php

declare(strict_types=1);

namespace App\User\Application\EventSubscriber;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Event\EmailChangeRequestedEvent;
use App\User\Domain\Factory\EmailChangeRequestFactoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

/**
 * Issues the confirmation token (sent to the NEW address) and the cancellation
 * token (sent to the OLD address) for a requested e-mail change. A newer
 * request replaces any earlier pending one.
 */
final readonly class EmailChangeRequestedEventSubscriber implements
    DomainEventSubscriberInterface
{
    private const TOKEN_BYTES = 32;

    public function __construct(
        private EmailChangeRequestRepositoryInterface $requestRepository,
        private EmailChangeRequestFactoryInterface $requestFactory,
        private MailerInterface $mailer,
        private EmailFactoryInterface $emailFactory,
        private TranslatorInterface $translator,
        private FrontendUrlFactory $frontendUrlFactory
    ) {
    }

    public function __invoke(EmailChangeRequestedEvent $event): void
    {
        $confirmationToken = bin2hex(random_bytes(self::TOKEN_BYTES));
        $cancellationToken = bin2hex(random_bytes(self::TOKEN_BYTES));

        $this->requestRepository->deleteByUserId($event->userId);
        $this->requestRepository->save($this->requestFactory->create(
            $confirmationToken,
            $cancellationToken,
            $event->userId,
            $event->oldEmail,
            $event->newEmail
        ));

        $this->mailer->send($this->createConfirmationEmail($event, $confirmationToken));
        $this->mailer->send($this->createNoticeEmail($event, $cancellationToken));
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{EmailChangeRequestedEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [EmailChangeRequestedEvent::class];
    }

    private function createConfirmationEmail(
        EmailChangeRequestedEvent $event,
        string $token
    ): \Symfony\Component\Mime\Email {
        $url = $this->frontendUrlFactory->create(
            '/email-change/confirm',
            ['token' => $token]
        );

        return $this->emailFactory->create(
            $event->newEmail,
            $this->translator->trans('email_change.confirm.subject'),
            $this->translator->trans('email_change.confirm.text', [
                'oldEmail' => $event->oldEmail,
                'confirmUrl' => $url,
                'tokenValue' => $token,
            ]),
            'email/confirm.html.twig'
        );
    }

    private function createNoticeEmail(
        EmailChangeRequestedEvent $event,
        string $token
    ): \Symfony\Component\Mime\Email {
        $url = $this->frontendUrlFactory->create(
            '/email-change/cancel',
            ['token' => $token]
        );

        return $this->emailFactory->create(
            $event->oldEmail,
            $this->translator->trans('email_change.requested.subject'),
            $this->translator->trans('email_change.requested.text', [
                'newEmail' => $event->newEmail,
                'cancelUrl' => $url,
                'tokenValue' => $token,
            ]),
            'email/confirm.html.twig'
        );
    }
}

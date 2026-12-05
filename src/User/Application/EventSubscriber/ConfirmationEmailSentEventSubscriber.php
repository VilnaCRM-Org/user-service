<?php

declare(strict_types=1);

namespace App\User\Application\EventSubscriber;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Event\ConfirmationEmailSentEvent;
use App\User\Domain\Repository\TokenRepositoryInterface;
use Psr\Log\LoggerInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final readonly class ConfirmationEmailSentEventSubscriber implements
    DomainEventSubscriberInterface
{
    public function __construct(
        private MailerInterface $mailer,
        private TokenRepositoryInterface $tokenRepository,
        private LoggerInterface $logger,
        private TranslatorInterface $translator,
        private EmailFactoryInterface $emailFactory,
        private FrontendUrlFactory $frontendUrlFactory
    ) {
    }

    public function __invoke(ConfirmationEmailSentEvent $event): void
    {
        $tokenValue = $event->tokenValue;
        $emailAddress = $event->emailAddress;

        // Read-only check: SendConfirmationEmailCommandHandler already saved
        // the token. Saving it again here could resurrect it after a
        // concurrent resend had replaced it.
        $token = $this->tokenRepository->find($tokenValue);
        if ($token === null) {
            // A resend replaced the token (or it expired) before this event
            // was handled; its link could no longer confirm the user.
            $this->logger->info(
                'Skipped a confirmation e-mail whose token is no longer current'
            );

            return;
        }

        $email = $this->createConfirmationEmail(
            $emailAddress,
            $this->createConfirmationUrl($tokenValue)
        );

        $this->mailer->send($email);

        $this->logger->info('Confirmation email sent', [
            'event' => 'user.confirmation_email.sent',
            'userId' => $token->getUserID(),
        ]);
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{ConfirmationEmailSentEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [ConfirmationEmailSentEvent::class];
    }

    private function createConfirmationUrl(string $tokenValue): string
    {
        return $this->frontendUrlFactory->create(
            '/confirm-email',
            ['token' => $tokenValue]
        );
    }

    private function createConfirmationEmail(
        string $emailAddress,
        string $confirmationUrl
    ): \Symfony\Component\Mime\Email {
        return $this->emailFactory->create(
            $emailAddress,
            $this->translator->trans('email.confirm.subject'),
            $this->translator->trans(
                'email.confirm.text',
                ['confirmationUrl' => $confirmationUrl]
            ),
            'email/email_confirmation.html.twig',
            [
                'confirmationUrl' => $confirmationUrl,
            ]
        );
    }
}

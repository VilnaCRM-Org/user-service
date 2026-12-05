<?php

declare(strict_types=1);

namespace App\User\Application\EventSubscriber;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Event\DomainEventSubscriberInterface;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Event\PasswordResetEmailSentEvent;
use Psr\Log\LoggerInterface;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Contracts\Translation\TranslatorInterface;

final readonly class PasswordResetEmailSentEventSubscriber implements
    DomainEventSubscriberInterface
{
    public function __construct(
        private MailerInterface $mailer,
        private LoggerInterface $logger,
        private TranslatorInterface $translator,
        private EmailFactoryInterface $emailFactory,
        private FrontendUrlFactory $frontendUrlFactory
    ) {
    }

    public function __invoke(PasswordResetEmailSentEvent $event): void
    {
        $tokenValue = $event->tokenValue;
        $emailAddress = $event->email;

        $resetUrl = $this->createResetUrl($tokenValue);
        $email = $this->createPasswordResetEmail(
            $emailAddress,
            $tokenValue,
            $resetUrl
        );

        $this->mailer->send($email);
        $this->logger->info('Password reset email sent', [
            'event' => 'user.password_reset_email.sent',
            'userId' => $event->userId,
        ]);
    }

    /**
     * @return array<string>
     *
     * @psalm-return list{PasswordResetEmailSentEvent::class}
     */
    #[\Override]
    public function subscribedTo(): array
    {
        return [PasswordResetEmailSentEvent::class];
    }

    private function createResetUrl(string $tokenValue): string
    {
        return $this->frontendUrlFactory->create(
            '/password-reset',
            ['token' => $tokenValue]
        );
    }

    private function createPasswordResetEmail(
        string $emailAddress,
        string $tokenValue,
        string $resetUrl
    ): \Symfony\Component\Mime\Email {
        return $this->emailFactory->create(
            $emailAddress,
            $this->translator->trans('email.password_reset.subject'),
            $this->translator->trans(
                'email.password_reset.text',
                ['tokenValue' => $tokenValue]
            ),
            'email/password_reset.html.twig',
            [
                'token' => $tokenValue,
                'resetUrl' => $resetUrl,
            ]
        );
    }
}

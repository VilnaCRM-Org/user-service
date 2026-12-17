<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\EventSubscriber;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\EventSubscriber\EmailChangeRequestedEventSubscriber;
use App\User\Application\Factory\EmailFactoryInterface;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Event\EmailChangeRequestedEvent;
use App\User\Domain\Factory\EmailChangeRequestFactoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use ArrayObject;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use PHPUnit\Framework\MockObject\Rule\AnyInvokedCount;
use PHPUnit\Framework\MockObject\Rule\InvokedCount;
use Symfony\Component\Mailer\MailerInterface;
use Symfony\Component\Mime\Email;
use Symfony\Contracts\Translation\TranslatorInterface;

final class EmailChangeRequestedEventSubscriberTest extends UnitTestCase
{
    private EmailChangeRequestRepositoryInterface&MockObject $repository;
    private EmailChangeRequestFactoryInterface&MockObject $requestFactory;
    private MailerInterface&MockObject $mailer;
    private EmailFactoryInterface&MockObject $emailFactory;
    private EmailChangeRequestedEventSubscriber $subscriber;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->repository = $this->createMock(EmailChangeRequestRepositoryInterface::class);
        $this->requestFactory = $this->createMock(EmailChangeRequestFactoryInterface::class);
        $this->mailer = $this->createMock(MailerInterface::class);
        $this->emailFactory = $this->createMock(EmailFactoryInterface::class);
        $translator = $this->createMock(TranslatorInterface::class);
        $translator->method('trans')->willReturnCallback(
            static fn (string $id, array $params = []): string => $id
                . json_encode($params, JSON_UNESCAPED_SLASHES)
        );
        $this->subscriber = new EmailChangeRequestedEventSubscriber(
            $this->repository,
            $this->requestFactory,
            $this->mailer,
            $this->emailFactory,
            $translator,
            new FrontendUrlFactory('https://app.test')
        );
    }

    public function testIssuesTokensStoresTheRequestAndMailsBothAddresses(): void
    {
        $event = new EmailChangeRequestedEvent('uid', 'old@example.com', 'new@example.com', 'eid');
        $request = $this->createRequest();
        $tokens = new ArrayObject();
        $captured = new ArrayObject();
        $this->stubRequestFactory($tokens, $request);
        $this->repository->expects($this->once())->method('deleteByUserId')->with('uid');
        $this->repository->expects($this->once())->method('save')->with($request);
        $this->stubEmailFactory($captured, $this->exactly(2));
        $this->mailer->expects($this->exactly(2))->method('send');

        $this->subscriber->__invoke($event);

        $issued = $tokens->getArrayCopy();
        $this->assertTokensIssued($issued);
        [$toNew, $toOld] = $captured->getArrayCopy();
        $this->assertConfirmationMail($toNew, $issued);
        $this->assertCancellationMail($toOld, $issued);
        $this->assertSame('email/confirm.html.twig', $toNew[3]);
    }

    public function testPassesTheExactTemplateContextToBothTranslations(): void
    {
        $event = new EmailChangeRequestedEvent('uid', 'old@example.com', 'new@example.com', 'eid');
        $tokens = new ArrayObject();
        $this->stubRequestFactory($tokens, $this->createRequest());
        $captured = new ArrayObject();
        $this->stubEmailFactory($captured, $this->any());

        $this->subscriber->__invoke($event);

        $contents = array_column($captured->getArrayCopy(), 2);
        $this->assertSame($this->expectedContents($tokens->getArrayCopy()), $contents);
    }

    public function testSubscribedTo(): void
    {
        $this->assertSame([EmailChangeRequestedEvent::class], $this->subscriber->subscribedTo());
    }

    private function createRequest(): EmailChangeRequest
    {
        return new EmailChangeRequest(
            'c',
            'x',
            'uid',
            'old@example.com',
            'new@example.com',
            new DateTimeImmutable('+1 day'),
            new DateTimeImmutable()
        );
    }

    /**
     * @param ArrayObject<int, string> $tokens
     */
    private function stubRequestFactory(ArrayObject $tokens, EmailChangeRequest $request): void
    {
        $this->requestFactory->expects($this->once())
            ->method('create')
            ->willReturnCallback(
                static function (
                    string $confirm,
                    string $cancel,
                    string $uid,
                    string $old,
                    string $new
                ) use (
                    $tokens,
                    $request
                ): EmailChangeRequest {
                    $tokens->exchangeArray([$confirm, $cancel, $uid, $old, $new]);

                    return $request;
                }
            );
    }

    /**
     * @param ArrayObject<int, array<int, string>> $captured
     */
    private function stubEmailFactory(
        ArrayObject $captured,
        InvokedCount|AnyInvokedCount $times
    ): void {
        $this->emailFactory->expects($times)
            ->method('create')
            ->willReturnCallback(
                static function (
                    string $to,
                    string $subject,
                    string $content,
                    string $template
                ) use ($captured): Email {
                    $captured->append([$to, $subject, $content, $template]);

                    return new Email();
                }
            );
    }

    /**
     * @param array<int, string> $tokens
     */
    private function assertTokensIssued(array $tokens): void
    {
        $this->assertSame(64, strlen($tokens[0]));
        $this->assertSame(64, strlen($tokens[1]));
        $this->assertNotSame($tokens[0], $tokens[1]);
        $this->assertSame(['uid', 'old@example.com', 'new@example.com'], array_slice($tokens, 2));
    }

    /**
     * @param array<int, string> $mail
     * @param array<int, string> $tokens
     */
    private function assertConfirmationMail(array $mail, array $tokens): void
    {
        $this->assertSame('new@example.com', $mail[0]);
        $this->assertSame('email_change.confirm.subject[]', $mail[1]);
        $this->assertStringContainsString(
            'https://app.test/email-change/confirm?token=' . $tokens[0],
            $mail[2]
        );
        $this->assertStringNotContainsString($tokens[1], $mail[2]);
    }

    /**
     * @param array<int, string> $mail
     * @param array<int, string> $tokens
     */
    private function assertCancellationMail(array $mail, array $tokens): void
    {
        $this->assertSame('old@example.com', $mail[0]);
        $this->assertSame('email_change.requested.subject[]', $mail[1]);
        $this->assertStringContainsString(
            'https://app.test/email-change/cancel?token=' . $tokens[1],
            $mail[2]
        );
        $this->assertStringNotContainsString($tokens[0], $mail[2]);
    }

    /**
     * @param array<int, string> $tokens
     *
     * @return array<int, string>
     */
    private function expectedContents(array $tokens): array
    {
        return [
            'email_change.confirm.text' . json_encode([
                'oldEmail' => 'old@example.com',
                'confirmUrl' => 'https://app.test/email-change/confirm?token=' . $tokens[0],
                'tokenValue' => $tokens[0],
            ], JSON_UNESCAPED_SLASHES),
            'email_change.requested.text' . json_encode([
                'newEmail' => 'new@example.com',
                'cancelUrl' => 'https://app.test/email-change/cancel?token=' . $tokens[1],
                'tokenValue' => $tokens[1],
            ], JSON_UNESCAPED_SLASHES),
        ];
    }
}
